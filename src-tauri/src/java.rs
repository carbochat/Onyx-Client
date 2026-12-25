use crate::{install::Status, util::*};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

const EXE: &str = if cfg!(windows) { "javaw.exe" } else { "java" };

/// Versione principale dal file `release`; None se assente o a 32 bit.
fn major(home: &Path) -> Option<u32> {
    let text = fs::read_to_string(home.join("release")).ok()?;
    let value = |key: &str| text.lines().find_map(|l| l.strip_prefix(key)).map(|v| v.trim_matches('"'));
    if value("OS_ARCH=").is_some_and(|a| ["x86", "i386", "i586"].contains(&a)) {
        return None;
    }
    let version = value("JAVA_VERSION=")?;
    version.strip_prefix("1.").unwrap_or(version).split(['.', '-', '+']).next()?.parse().ok()
}

fn system(ver: u32, mc: &Path) -> Option<PathBuf> {
    let mut homes: Vec<PathBuf> = env::var_os("JAVA_HOME").map(PathBuf::from).into_iter().collect();
    for var in ["ProgramFiles", "ProgramW6432"] {
        if let Some(pf) = env::var_os(var).map(PathBuf::from) {
            for vendor in ["Eclipse Adoptium", "Java", "Zulu", "Microsoft"] {
                homes.extend(fs::read_dir(pf.join(vendor)).into_iter().flatten().flatten().map(|e| e.path()));
            }
        }
    }
    // Runtime del launcher ufficiale.
    let component = if ver == 8 { "jre-legacy" } else { "java-runtime-epsilon" };
    homes.push(mc.join("runtime").join(component).join("windows-x64").join(component));
    if let Some(path) = env::var_os("PATH") {
        homes.extend(env::split_paths(&path).filter_map(|p| p.parent().map(Path::to_path_buf)));
    }
    homes
        .into_iter()
        .find(|h| major(h) == Some(ver) && h.join("bin").join(EXE).is_file())
        .map(|h| h.join("bin").join(EXE))
}

fn unzip(archive: &Path, dest: &Path) -> Res<()> {
    let file = fs::File::open(archive).map_err(|e| err("Impossibile aprire", archive, e))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| err("Archivio Java corrotto", archive, e))?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| err("Archivio Java corrotto", archive, e))?;
        // Rimuove la cartella radice "jdk…-jre"; enclosed_name blocca le risalite.
        let Some(rel) = entry.enclosed_name().map(|p| p.components().skip(1).collect::<PathBuf>()) else { continue };
        if entry.is_dir() || rel.as_os_str().is_empty() {
            continue;
        }
        let out = dest.join(rel);
        if let Some(dir) = out.parent() {
            mkdir(dir)?;
        }
        let mut f = fs::File::create(&out).map_err(|e| err("Impossibile scrivere", &out, e))?;
        std::io::copy(&mut entry, &mut f).map_err(|e| err("Impossibile scrivere", &out, e))?;
    }
    Ok(())
}

/// Percorso manuale, poi `.onyx/runtime/java-<ver>`, poi sistema, poi download Adoptium.
pub fn ensure(ver: u32, custom: &str, mc: &Path, onyx: &Path, status: Status) -> Res<PathBuf> {
    let custom = custom.trim().trim_matches('"');
    if !custom.is_empty() {
        let mut p = PathBuf::from(custom);
        if p.is_dir() {
            p = if p.join("bin").is_dir() { p.join("bin").join(EXE) } else { p.join(EXE) };
        }
        return if p.is_file() { Ok(p) } else { Err(format!("Java non trovato: {}", p.display())) };
    }
    let runtime = onyx.join("runtime");
    let home = runtime.join(format!("java-{ver}"));
    let exe = home.join("bin").join(EXE);
    if exe.is_file() {
        return Ok(exe);
    }
    if let Some(p) = system(ver, mc) {
        return Ok(p);
    }
    if !cfg!(all(windows, target_arch = "x86_64")) {
        return Err(format!("Installa Java {ver}: il download automatico è solo per Windows x64"));
    }
    status(&format!("Scarico Java {ver}…"));
    let archive = runtime.join(format!("java-{ver}.zip"));
    let url = format!("https://api.adoptium.net/v3/binary/latest/{ver}/ga/windows/x64/jre/hotspot/normal/eclipse");
    download(&url, &archive, None)?;
    status(&format!("Installo Java {ver}…"));
    // Estrazione in cartella temporanea: un'interruzione non lascia un runtime a metà.
    let temp = runtime.join(format!("java-{ver}.tmp"));
    let _ = fs::remove_dir_all(&temp);
    unzip(&archive, &temp)?;
    let _ = fs::remove_dir_all(&home);
    fs::rename(&temp, &home).map_err(|e| err("Impossibile installare Java in", &home, e))?;
    let _ = fs::remove_file(&archive);
    if exe.is_file() {
        Ok(exe)
    } else {
        Err(format!("Java {ver} installato ma eseguibile assente: {}", exe.display()))
    }
}
