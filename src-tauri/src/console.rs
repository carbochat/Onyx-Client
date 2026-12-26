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

pub fn cause(text: &str) -> &'static str {
    let has = |words: &[&str]| words.iter().any(|w| text.contains(w));
    if has(&["getsockopt", "Connection timed out", "UnknownHostException", "Connection refused"]) {
        "Errore di rete: server o connessione non raggiungibili. Controlla connessione e firewall, poi riprova."
    } else if has(&["UnsupportedClassVersionError", "richiede Java"]) {
        "La mod è compilata per una versione di Java non compatibile."
    } else if has(&["Mixin", "mixin"]) {
        "Errore Mixin: la mod è in conflitto con il gioco o con un'altra mod."
    } else if has(&["Incompatible mods", "requires", "dipendenza mancante"]) {
        "Manca una dipendenza o due mod sono incompatibili."
    } else if has(&["NoClassDefFoundError", "ClassNotFoundException", "NoSuchMethodError", "NoSuchFieldError"]) {
        "Una mod usa codice assente in questa versione: è incompatibile o le manca una libreria."
    } else if has(&["OutOfMemoryError", "Could not reserve enough space"]) {
        "Memoria insufficiente: cambia la RAM assegnata e riprova."
    } else {
        "Il gioco si è chiuso con un errore. Riprova; se si ripete, copia il report."
    }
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
    let mods: Vec<String> = files::list(files::Kind::Mods)?
        .into_iter()
        .map(|m| format!("[{}] {}", if m.enabled { "x" } else { " " }, m.name))
        .collect();
    Ok(redact(&format!(
        "Onyx {} · 1.8.9 Ornithe · GraalVM 25 · {} {}\n\n== Mod ==\n{}\n\n== launcher.log ==\n{}\n\n== gioco ==\n{}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        mods.join("\n"),
        tail(dir.join("launcher.log"), 200),
        tail(dir.join("logs").join("game.log"), 150),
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
        assert!(super::cause("Connection timed out: getsockopt").starts_with("Errore di rete"));
    }
}
