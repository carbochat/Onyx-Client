//! Dichiara l'avvio riuscito solo quando 1.8.9 ha creato la finestra.
use crate::util::*;
use std::{
    fs,
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// Riga che Minecraft 1.8.9 scrive subito dopo aver creato la finestra.
const READY: &str = "LWJGL Version";
const FATAL: [&str; 4] = [
    "---- Minecraft Crash Report ----",
    "Incompatible mods found",
    "net.fabricmc.loader.impl.FormattedException",
    "Could not create the Java Virtual Machine",
];

fn read(path: &Path) -> String {
    fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}

/// Ultime righe utili dell'output, per mostrare la causa nella GUI.
fn reason(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let cause = lines.iter().find(|l| l.contains("Exception") || l.contains("Error"));
    let line = cause.or_else(|| lines.last()).copied().unwrap_or("nessun output");
    line.chars().take(300).collect()
}

fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

pub fn run(cmd: &mut Command, log_path: &Path, timeout: Duration, settle: Duration) -> Res<()> {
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
            return Err(format!("Java si è chiuso ({status}): {}", reason(&read(log_path))));
        }
        if FATAL.iter().any(|f| text.contains(f)) {
            stop(&mut child);
            return Err(reason(&text));
        }
        if ready.is_none() && text.contains(READY) {
            ready = Some(Instant::now());
        }
        // Dopo la finestra il processo deve restare vivo ancora un po'.
        if ready.is_some_and(|t| t.elapsed() >= settle) {
            break;
        }
        if ready.is_none() && start.elapsed() >= timeout {
            stop(&mut child);
            return Err(format!("Nessuna finestra dopo {} s: {}", timeout.as_secs(), reason(&text)));
        }
    }
    thread::spawn(move || match child.wait() {
        Ok(s) => log("gioco", &format!("chiuso con {s}")),
        Err(e) => log("gioco", &e.to_string()),
    });
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn case(name: &str, script: &str) -> Res<()> {
        let path = std::env::temp_dir().join(format!("onyx-watch-{name}.log"));
        let ms = Duration::from_millis;
        run(Command::new("sh").args(["-c", script]), &path, ms(1500), ms(600))
    }

    #[test]
    fn outcomes() {
        assert!(case("ok", "echo 'LWJGL Version: 2.9.4'; sleep 3").is_ok());
        assert!(case("exit0", "exit 0").is_err());
        assert!(case("crash", "echo 'LWJGL Version'; exit 1").is_err());
        assert!(case("hang", "sleep 5").is_err());
        assert!(case("mods", "echo 'Incompatible mods found'; sleep 5").is_err());
    }
}
