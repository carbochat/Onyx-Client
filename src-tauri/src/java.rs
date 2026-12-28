//! Java 8 in .onyx/runtimes, scaricato automaticamente.
use crate::util::*;
use std::{
    fs,
    path::{Path, PathBuf},
};

const EXE: &str = if cfg!(windows) { "java.exe" } else { "java" };

/// (messaggio, percentuale) per la barra di avanzamento.
pub type Progress<'a> = &'a dyn Fn(&str, Option<u32>);

fn unzip(archive: &Path, dest: &Path, progress: Progress) -> Res<()> {
    let file = fs::File::open(archive).map_err(|e| err("Impossibile aprire", archive, e))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| err("Archivio Java corrotto", archive, e))?;
    let total = zip.len();
    for i in 0..total {
        let mut entry = zip.by_index(i).map_err(|e| err("Archivio Java corrotto", archive, e))?;
        // enclosed_name blocca le risalite di percorso.
        let Some(rel) = entry.enclosed_name() else { continue };
        let out = dest.join(rel);
        if entry.is_dir() {
            mkdir(&out)?;
            continue;
        }
        if let Some(dir) = out.parent() {
            mkdir(dir)?;
        }
        let mut f = unlock(|| fs::File::create(&out)).map_err(|e| err("Impossibile scrivere", &out, e))?;
        std::io::copy(&mut entry, &mut f).map_err(|e| err("Impossibile scrivere", &out, e))?;
        if i % 25 == 0 {
            progress("Installo Java…", Some((i * 100 / total) as u32));
        }
    }
    Ok(())
}

/// Eseguibile se la cartella contiene Java `version` a 64 bit.
fn temurin(home: &Path, version: u32) -> Option<PathBuf> {
    let release = fs::read_to_string(home.join("release")).ok()?;
    let prefix = if version == 8 { "JAVA_VERSION=\"1.8".to_string() } else { format!("JAVA_VERSION=\"{version}") };
    if !release.lines().any(|l| l.starts_with(&prefix)) || release.contains("i586") {
        return None;
    }
    let bin = home.join("bin");
    let javaw = bin.join("javaw.exe");
    let java = bin.join(EXE);
    java.is_file().then(|| if cfg!(windows) && javaw.is_file() { javaw } else { java })
}

fn find_in(dir: &Path, depth: u8, version: u32) -> Option<PathBuf> {
    temurin(dir, version).or_else(|| {
        if depth == 0 {
            return None;
        }
        fs::read_dir(dir).ok()?.flatten().filter(|e| e.path().is_dir()).find_map(|e| find_in(&e.path(), depth - 1, version))
    })
}

/// Java 8/17: runtime locale, launcher ufficiale (solo 8), altrimenti Eclipse Temurin.
fn ensure_temurin(version: u32, onyx: &Path, mc: &Path, progress: Progress) -> Res<PathBuf> {
    let runtimes = onyx.join("runtimes");
    let home = runtimes.join(format!("java-{version}"));
    if let Some(java) = find_in(&home, 2, version) {
        return Ok(java);
    }
    if version == 8 {
        if let Some(java) = find_in(&mc.join("runtime").join("jre-legacy"), 3, 8) {
            return Ok(java);
        }
    }
    if !cfg!(all(windows, target_arch = "x86_64")) {
        return Err(format!("Il download automatico di Java {version} è disponibile solo per Windows x64"));
    }
    mkdir(&runtimes)?;
    let list = get_json(&format!(
        "https://api.adoptium.net/v3/assets/latest/{version}/hotspot?architecture=x64&image_type=jre&os=windows&vendor=eclipse"
    ))?;
    let package = &list[0]["binary"]["package"];
    let url = package["link"].as_str().ok_or_else(|| format!("Java {version} non disponibile"))?;
    let (archive, temp) = (runtimes.join(format!("java-{version}.zip")), runtimes.join(format!("java-{version}.tmp")));
    let message = format!("Scarico Java {version}…");
    download_with(url, &archive, package["checksum"].as_str(), &mut |done, total| {
        progress(&message, total.map(|t| (done * 100 / t.max(1)) as u32));
    })?;
    let _ = fs::remove_dir_all(&temp);
    unzip(&archive, &temp, progress)?;
    let _ = fs::remove_dir_all(&home);
    unlock(|| fs::rename(&temp, &home)).map_err(|e| err("Impossibile installare Java in", &home, e))?;
    let _ = fs::remove_file(&archive);
    find_in(&home, 2, version).ok_or_else(|| format!("Java {version}: bin/java assente"))
}

/// Unico runtime supportato: Java 8.
pub fn ensure(onyx: &Path, mc: &Path, progress: Progress) -> Res<PathBuf> {
    ensure_temurin(8, onyx, mc, progress)
}
