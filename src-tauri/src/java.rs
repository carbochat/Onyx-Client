use crate::{install::Status, util::*};
use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

const EXE: &str = if cfg!(windows) { "java.exe" } else { "java" };

/// Su Windows preferisce javaw.exe (senza console).
fn launcher(home: &Path) -> Option<PathBuf> {
    let bin = home.join("bin");
    let java = bin.join(EXE);
    if !java.is_file() {
        return None;
    }
    let javaw = bin.join("javaw.exe");
    Some(if cfg!(windows) && javaw.is_file() { javaw } else { java })
}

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

/// Cartelle fino a `depth` livelli che contengono bin/java.
fn homes(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    if launcher(dir).is_some() {
        out.push(dir.to_path_buf());
    } else if depth > 0 {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            if entry.path().is_dir() {
                homes(&entry.path(), depth - 1, out);
            }
        }
    }
}

pub fn find(ver: u32, mc: &Path, onyx: &Path) -> Option<PathBuf> {
    let mut found = Vec::new();
    for dir in ["runtimes", "runtime"] {
        homes(&onyx.join(dir), 3, &mut found);
    }
    if let Some(p) = env::var_os("JAVA_HOME") {
        homes(Path::new(&p), 0, &mut found);
    }
    for var in ["ProgramFiles", "ProgramW6432"] {
        if let Some(pf) = env::var_os(var).map(PathBuf::from) {
            for vendor in ["Eclipse Adoptium", "Java", "Zulu", "Microsoft"] {
                homes(&pf.join(vendor), 1, &mut found);
            }
        }
    }
    // Runtime del launcher ufficiale.
    let component = if ver == 8 { "jre-legacy" } else { "java-runtime-epsilon" };
    homes(&mc.join("runtime").join(component), 2, &mut found);
    if let Some(path) = env::var_os("PATH") {
        found.extend(env::split_paths(&path).filter_map(|p| p.parent().map(Path::to_path_buf)));
    }
    found.iter().find(|h| major(h) == Some(ver)).and_then(|h| launcher(h))
}

/// Versione principale di un eseguibile (o cartella) Java scelto a mano.
pub fn major_of(path: &str) -> Option<u32> {
    let path = Path::new(path.trim().trim_matches('"'));
    path.ancestors().take(3).find_map(major)
}

#[derive(serde::Serialize)]
pub struct Runtime {
    pub loader: &'static str,
    /// Major di Java che verrà usata.
    pub java: u32,
    /// Percorso manuale compatibile, altrimenti vuoto (automatico).
    pub custom: String,
}

/// Unica regola per avvio e Mod Browser: modalità + eventuale javaw manuale.
#[tauri::command]
pub fn runtime_info(mode: String, java_path: String) -> Runtime {
    let guess = if mode == "8" { "legacy" } else { "ornithe" };
    let config = crate::settings::effective(guess);
    let manual = if config.javaw.trim().is_empty() { java_path } else { config.javaw };
    let found = if manual.trim().is_empty() { None } else { major_of(&manual) };
    let legacy = mode == "8" || (mode != "25" && found == Some(8));
    let fits = |v: u32| if legacy { v == 8 } else { v >= 17 };
    let custom = match found {
        Some(v) if fits(v) => manual,
        // Senza file `release` la versione è ignota: si rispetta la scelta.
        None => manual,
        Some(v) => {
            warn("java", &format!("Java {v} manuale non adatta al loader scelto: uso quella automatica"));
            String::new()
        }
    };
    let java = found.filter(|v| fits(*v)).unwrap_or(if legacy { 8 } else { 25 });
    Runtime { loader: if legacy { "legacy-fabric" } else { "ornithe" }, java, custom }
}

type Package = (String, Option<String>);

fn adoptium(v: &Value, pointer: &str) -> Option<Package> {
    let p = v.pointer(pointer)?;
    Some((p["link"].as_str()?.into(), p["checksum"].as_str().map(String::from)))
}

/// Fonti in ordine di preferenza; ognuna è interrogata solo se le precedenti falliscono.
fn source(index: usize, ver: u32) -> Res<Option<Package>> {
    let api = "https://api.adoptium.net/v3";
    let query = "architecture=x64&image_type=jre&os=windows&vendor=eclipse";
    Ok(match index {
        0 => adoptium(&get_json(&format!("{api}/assets/latest/{ver}/hotspot?{query}"))?, "/0/binary/package"),
        1 => adoptium(
            &get_json(&format!("{api}/assets/feature_releases/{ver}/ga?{query}&page_size=1"))?,
            "/0/binaries/0/package",
        ),
        2 => Some((format!("{api}/binary/latest/{ver}/ga/windows/x64/jre/hotspot/normal/eclipse"), None)),
        3 => get_json(&format!(
            "https://api.azul.com/metadata/v1/zulu/packages/?java_version={ver}&os=windows&arch=x64&archive_type=zip&java_package_type=jre&javafx_bundled=false&release_status=ga&availability_types=CA&latest=true&page_size=1"
        ))?[0]["download_url"]
            .as_str()
            .map(|u| (u.into(), None)),
        // Microsoft non pubblica OpenJDK 8.
        4 => (ver > 8).then(|| (format!("https://aka.ms/download-jdk/microsoft-jdk-{ver}-windows-x64.zip"), None)),
        _ => get_json(&format!("https://api.github.com/repos/adoptium/temurin{ver}-binaries/releases/latest"))?["assets"]
            .as_array()
            .and_then(|a| {
                a.iter().find(|x| {
                    x["name"].as_str().is_some_and(|n| n.contains("jre_x64_windows_hotspot") && n.ends_with(".zip"))
                })
            })
            .and_then(|x| {
                let digest = x["digest"].as_str().and_then(|d| d.strip_prefix("sha256:"));
                Some((x["browser_download_url"].as_str()?.into(), digest.map(String::from)))
            }),
    })
}

fn unzip(archive: &Path, dest: &Path) -> Res<()> {
    let file = fs::File::open(archive).map_err(|e| err("Impossibile aprire", archive, e))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| err("Archivio Java corrotto", archive, e))?;
    for i in 0..zip.len() {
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
    }
    Ok(())
}

fn install(ver: u32, package: Package, runtimes: &Path) -> Res<PathBuf> {
    let archive = runtimes.join(format!("java-{ver}.zip"));
    let temp = runtimes.join(format!("java-{ver}.tmp"));
    let home = runtimes.join(format!("java-{ver}"));
    download(&package.0, &archive, package.1.as_deref())?;
    let _ = fs::remove_dir_all(&temp);
    unzip(&archive, &temp)?;
    // La cartella utile può essere annidata una o due volte.
    let mut found = Vec::new();
    homes(&temp, 3, &mut found);
    let inner = found.first().ok_or("Archivio senza bin/java")?;
    let _ = fs::remove_dir_all(&home);
    unlock(|| fs::rename(inner, &home)).map_err(|e| err("Impossibile installare Java in", &home, e))?;
    let _ = fs::remove_dir_all(&temp);
    let _ = fs::remove_file(&archive);
    launcher(&home).ok_or_else(|| "bin/java assente dopo l'estrazione".into())
}

/// Percorso manuale, poi Java già presente, poi download.
pub fn ensure(ver: u32, custom: &str, mc: &Path, onyx: &Path, status: Status) -> Res<PathBuf> {
    let custom = custom.trim().trim_matches('"');
    if !custom.is_empty() {
        let p = PathBuf::from(custom);
        let found = if p.is_file() { Some(p) } else { launcher(&p).or_else(|| launcher(p.parent()?)) };
        match found {
            Some(p) => return Ok(p),
            None => warn("java", &format!("percorso manuale non valido, uso quello automatico: {custom}")),
        }
    }
    if let Some(p) = find(ver, mc, onyx) {
        return Ok(p);
    }
    if !cfg!(all(windows, target_arch = "x86_64")) {
        return Err(format!("Installa Java {ver}: il download automatico è solo per Windows x64"));
    }
    let runtimes = onyx.join("runtimes");
    mkdir(&runtimes)?;
    for index in 0..6 {
        status(&format!("Scarico Java {ver} (fonte {})…", index + 1));
        let result = source(index, ver).and_then(|p| p.map(|p| install(ver, p, &runtimes)).transpose());
        match result {
            Ok(Some(path)) => return Ok(path),
            Ok(None) => log("java", &format!("fonte {} senza pacchetto per Java {ver}", index + 1)),
            Err(e) => log("java", &format!("fonte {} fallita: {e}", index + 1)),
        }
    }
    Err(format!("Java {ver} non installabile: controlla la rete (dettagli in launcher.log)"))
}
