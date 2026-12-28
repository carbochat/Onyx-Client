//! Click GUI (Right Shift): agente Java incluso nel launcher, sorgente in `overlay/`.
use crate::util::*;
use std::{
    fs,
    path::{Path, PathBuf},
};

const JAR: &[u8] = include_bytes!("../assets/onyx-overlay.jar");

pub fn install(onyx: &Path) -> Res<PathBuf> {
    let path = onyx.join("onyx-overlay.jar");
    if fs::read(&path).map_or(true, |current| current != JAR) {
        unlock(|| fs::write(&path, JAR)).map_err(|e| err("Impossibile scrivere (gioco aperto?)", &path, e))?;
    }
    Ok(path)
}

pub fn args(jar: &Path, game: &Path, mods: &[String]) -> [String; 3] {
    [
        format!("-javaagent:{}", jar.display()),
        format!("-Donyx.config={}", game.join("config").join("onyx-overlay.properties").display()),
        format!("-Donyx.mods={}", mods.join(";")),
    ]
}
