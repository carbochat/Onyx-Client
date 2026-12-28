//! Dichiara l'avvio riuscito solo quando 1.8.9 ha creato la finestra.
use crate::util::*;
use std::{
    fs,
    path::Path,
    process::{Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

/// Righe che compaiono solo a finestra creata; le mod possono sopprimerne alcune.
const READY: [&str; 4] = ["LWJGL Version", "Sound engine started", "OpenAL initialized", "textures-atlas"];
const FATAL: [&str; 4] = [
    "---- Minecraft Crash Report ----",
    "Incompatible mods found",
    "net.fabricmc.loader.impl.FormattedException",
    "Could not create the Java Virtual Machine",
];

fn read(path: &Path) -> String {
    fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}

/// Numero di mod dichiarato dal loader ("Loading N mods:"), con il relativo elenco.
pub fn loaded_mods(log_path: &Path) -> Option<(u32, String)> {
    let text = read(log_path);
    for (at, _) in text.match_indices("Loading ") {
        let rest = &text[at + 8..];
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if rest[digits.len()..].starts_with(" mod") {
            let list: Vec<&str> = rest
                .lines()
                .skip(1)
                .map(str::trim)
                .take_while(|l| l.starts_with('-') || l.starts_with('|') || l.starts_with('\\'))
                .collect();
            return Some((digits.parse().ok()?, list.join(" ")));
        }
    }
    None
}

/// L'eccezione Java vera: descrizione del crash report, altrimenti l'ultima causa.
pub fn reason(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let java_error = |l: &&&str| (l.contains("Exception") || l.contains("Error:")) && !l.starts_with("at ");
    let report = lines.iter().position(|l| l.starts_with("Description:")).map(|i| {
        let exception = lines[i + 1..].iter().find(java_error).copied().unwrap_or("");
        format!("{} {exception}", lines[i])
    });
    let found = report
        .or_else(|| lines.iter().rev().find(|l| l.starts_with("Caused by:")).map(|l| l.to_string()))
        .or_else(|| lines.iter().find(java_error).map(|l| l.to_string()))
        .or_else(|| lines.last().map(|l| l.to_string()))
        .unwrap_or_else(|| "nessun output".into());
    found.chars().take(400).collect()
}

pub const CLEAN_EXIT: &str = "Minecraft si è chiuso normalmente (exit code 0) prima di mostrare la finestra";

pub enum Event {
    /// Riga con un errore di rete comparsa mentre si gioca.
    Network(String),
    Exit(Option<ExitStatus>),
}

/// `Ok(false)`: processo ancora attivo ma finestra non rilevata.
pub fn run(
    cmd: &mut Command,
    log_path: &Path,
    timeout: Duration,
    settle: Duration,
    on_event: impl Fn(Event) + Send + 'static,
) -> Res<bool> {
    let out = fs::File::create(log_path).map_err(|e| err("Impossibile creare", log_path, e))?;
    let errors = out.try_clone().map_err(|e| err("Impossibile aprire", log_path, e))?;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(errors)
        .spawn()
        .map_err(|e| format!("Java non avviabile: {e}"))?;
    log("gioco", &format!("processo avviato, PID {}", child.id()));
    let start = Instant::now();
    let mut ready: Option<Instant> = None;
    loop {
        thread::sleep(Duration::from_millis(250));
        let text = read(log_path);
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            // Uscita pulita: non è un errore di mod.
            if status.success() {
                return Err(CLEAN_EXIT.into());
            }
            return Err(format!("Java si è chiuso ({status}): {}", reason(&read(log_path))));
        }
        // Errore fatale: chiude il processo così la mod colpevole può essere isolata.
        if FATAL.iter().any(|f| text.contains(f)) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(reason(&text));
        }
        if ready.is_none() && READY.iter().any(|r| text.contains(r)) {
            ready = Some(Instant::now());
        }
        // Dopo la finestra il processo deve restare vivo ancora un po'.
        if ready.is_some_and(|t| t.elapsed() >= settle) {
            break;
        }
        // Un gioco in esecuzione non viene mai chiuso solo perché manca il segnale.
        if ready.is_none() && start.elapsed() >= timeout {
            break;
        }
    }
    let path = log_path.to_path_buf();
    thread::spawn(move || {
        let mut network = false;
        let status = loop {
            match child.try_wait() {
                Ok(None) => thread::sleep(Duration::from_secs(2)),
                Ok(status) => break status,
                Err(e) => {
                    log("gioco", &e.to_string());
                    break None;
                }
            }
            let text = read(&path);
            let line = text.lines().find(|l| {
                ["getsockopt", "UnknownHostException", "Connection refused"].iter().any(|w| l.contains(w))
            });
            if let Some(line) = line.filter(|_| !network) {
                network = true;
                on_event(Event::Network(line.trim().to_string()));
            }
        };
        log("gioco", &format!("chiuso con {status:?}"));
        on_event(Event::Exit(status));
    });
    Ok(ready.is_some())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn case(name: &str, script: &str) -> Res<bool> {
        let path = std::env::temp_dir().join(format!("onyx-watch-{name}.log"));
        let ms = Duration::from_millis;
        run(Command::new("sh").args(["-c", script]), &path, ms(1500), ms(600), |_| {})
    }

    #[test]
    fn real_exception() {
        let crash = "x Exception early\n---- Minecraft Crash Report ----\nDescription: Ticking screen\n\njava.lang.IllegalAccessError: no\n\tat a.b";
        assert_eq!(reason(crash), "Description: Ticking screen java.lang.IllegalAccessError: no");
    }

    #[test]
    fn mod_list() {
        let path = std::env::temp_dir().join("onyx-watch-list.log");
        fs::write(&path, "[INFO]: Loading 2 mods:\n\t- evergreenhud 3.10.6\n\t- oneconfig 1.13.0\nx").unwrap();
        let (n, list) = loaded_mods(&path).unwrap();
        assert_eq!(n, 2);
        assert!(list.contains("evergreenhud"));
    }

    #[test]
    fn outcomes() {
        assert_eq!(case("ok", "echo 'LWJGL Version: 2.9.4'; sleep 3"), Ok(true));
        assert!(case("exit0", "exit 0").is_err());
        assert!(case("crash", "echo 'LWJGL Version'; exit 1").is_err());
        assert_eq!(case("hang", "sleep 5"), Ok(false));
        assert!(case("mods", "echo 'Incompatible mods found'; sleep 5").is_err());
    }
}
