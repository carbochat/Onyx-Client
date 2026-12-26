//! Accesso a launcher.log per la scheda Console.
use crate::util::*;
use std::fs;

#[tauri::command]
pub fn read_log() -> Res<String> {
    let path = onyx_dir()?.join("launcher.log");
    let bytes = match fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(String::new()),
        Err(e) => return Err(err("Impossibile leggere", &path, e)),
    };
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    Ok(lines[lines.len().saturating_sub(1000)..].join("\n"))
}

#[tauri::command]
pub fn clear_log() -> Res<()> {
    let dir = onyx_dir()?;
    let _ = fs::remove_file(dir.join("launcher.old.log"));
    let path = dir.join("launcher.log");
    fs::write(&path, "").map_err(|e| err("Impossibile svuotare", &path, e))
}
