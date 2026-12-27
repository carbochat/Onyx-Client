//! Istanze isolate in .onyx/instances/<id>. `dir()` è l'unico percorso attivo usato dal launcher.
use crate::{deps, util::*};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const JAVA: [u32; 3] = [25, 17, 8];
const SUBDIRS: [&str; 5] = ["mods", "config", "logs", "resourcepacks", "shaderpacks"];
/// Cartelle e file di gioco che prima stavano direttamente in .onyx.
const LEGACY: [&str; 13] = [
    "mods", "config", "resourcepacks", "shaderpacks", "saves", "screenshots", "OneConfig", "oneconfig",
    "options.txt", "servers.dat", "optionsof.txt", "preset.done", "autodisabled.txt",
];

#[derive(Serialize, Deserialize, Clone)]
pub struct Instance {
    pub id: String,
    pub nome: String,
    pub loader: String,
    pub java_version: u32,
    /// Ultimo eseguibile usato (informativo).
    pub java_path: String,
    pub jvm_flags: String,
    pub created_at: u64,
}

fn root() -> Res<PathBuf> {
    Ok(onyx_dir()?.join("instances"))
}

fn path_of(id: &str) -> Res<PathBuf> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err(format!("Istanza non valida: {id}"));
    }
    Ok(root()?.join(id))
}

pub fn flags(java: u32) -> &'static str {
    if java >= 25 {
        "-Djava.net.preferIPv4Stack=true -Djava.net.preferIPv6Addresses=false -Dio.netty.tryReflectionSetAccessible=true"
    } else {
        "-Djava.net.preferIPv4Stack=true"
    }
}

pub fn save(instance: &Instance) -> Res<()> {
    let dir = path_of(&instance.id)?;
    for sub in SUBDIRS {
        mkdir(&dir.join(sub))?;
    }
    let path = dir.join("instance.json");
    let body = serde_json::to_string_pretty(instance).map_err(|e| e.to_string())?;
    fs::write(&path, body).map_err(|e| err("Impossibile salvare", &path, e))
}

fn load(id: &str) -> Res<Instance> {
    let v = read_json(&path_of(id)?.join("instance.json"))?;
    serde_json::from_value(v).map_err(|e| format!("instance.json non valido ({id}): {e}"))
}

fn default_loader(java: u32) -> &'static str {
    if java == 8 { "legacy-fabric" } else { "ornithe" }
}

fn label(java: u32, loader: &str) -> String {
    let loader = match loader {
        "legacy-fabric" => "Legacy Fabric",
        "forge" => "Forge",
        _ => "Ornithe",
    };
    format!("1.8.9 {loader} · Java {java}")
}

fn create(id: &str, java: u32, loader: &str) -> Res<Instance> {
    let instance = Instance {
        id: id.into(),
        nome: label(java, loader),
        loader: loader.into(),
        java_version: java,
        java_path: String::new(),
        jvm_flags: flags(java).into(),
        created_at: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
    };
    save(&instance)?;
    Ok(instance)
}

fn set_active(id: &str) -> Res<()> {
    let path = onyx_dir()?.join("active_instance.txt");
    fs::write(&path, id).map_err(|e| err("Impossibile salvare", &path, e))
}

pub fn active() -> Res<Instance> {
    let saved = fs::read_to_string(onyx_dir()?.join("active_instance.txt")).unwrap_or_default();
    load(saved.trim()).or_else(|_| load("java-25"))
}

pub fn dir() -> Res<PathBuf> {
    path_of(&active()?.id)
}

/// Crea i preset e sposta una sola volta i dati della vecchia cartella unica in java-25.
pub fn setup() -> Res<()> {
    let onyx = onyx_dir()?;
    let first = !root()?.join("java-25").join("instance.json").exists();
    for java in JAVA {
        let id = format!("java-{java}");
        match load(&id) {
            Err(_) => {
                create(&id, java, default_loader(java))?;
            }
            // La 0.10 creava l'istanza Java 8 con Ornithe e senza mod.
            Ok(mut i) if java == 8 && i.loader == "ornithe" => {
                i.loader = "legacy-fabric".into();
                i.nome = label(8, "legacy-fabric");
                save(&i)?;
            }
            Ok(_) => {}
        }
    }
    if !first {
        return Ok(());
    }
    let target = path_of("java-25")?;
    for name in LEGACY {
        let (from, to) = (onyx.join(name), target.join(name));
        if !from.exists() {
            continue;
        }
        // Rimuove solo la cartella vuota appena creata, mai dati.
        let _ = fs::remove_dir(&to);
        if !to.exists() {
            if let Err(e) = unlock(|| fs::rename(&from, &to)) {
                warn("istanze", &err("Impossibile spostare", &from, e));
            }
        }
    }
    for sub in SUBDIRS {
        mkdir(&target.join(sub))?;
    }
    for entry in fs::read_dir(target.join("mods")).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.to_lowercase().contains("axolotl") && name.ends_with(".jar") {
            deps::disable(&target.join("mods"), &name);
        }
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> Res<()> {
    if from.is_dir() {
        mkdir(to)?;
        for entry in fs::read_dir(from).map_err(|e| err("Impossibile leggere", from, e))?.flatten() {
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else if from.is_file() {
        fs::copy(from, to).map_err(|e| err("Copia fallita", from, e))?;
    }
    Ok(())
}

#[derive(Serialize)]
pub struct Overview {
    pub active: String,
    pub list: Vec<Instance>,
}

#[tauri::command]
pub fn list_instances() -> Res<Overview> {
    let mut list: Vec<Instance> = fs::read_dir(root()?)
        .map_err(|e| e.to_string())?
        .flatten()
        .filter_map(|e| load(e.file_name().to_str()?).ok())
        .collect();
    list.sort_by_key(|i| (i.created_at, i.id.clone()));
    Ok(Overview { active: active()?.id, list })
}

#[tauri::command]
pub fn select_instance(id: String) -> Res<()> {
    load(&id)?;
    set_active(&id)
}

/// Nuova cartella separata: copia impostazioni e solo le mod compatibili con quella Java.
#[tauri::command]
pub async fn clone_instance(java: u32, forge: bool) -> Res<String> {
    if !JAVA.contains(&java) || (forge && java != 8) {
        return Err("Versione Java non supportata".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let previous = active()?;
        let source = dir()?;
        let loader = if forge { "forge" } else { default_loader(java) };
        let prefix = if forge { "forge".to_string() } else { format!("java-{java}") };
        let id = (2..).map(|n| format!("{prefix}-{n}")).find(|id| load(id).is_err()).ok_or("Troppe istanze")?;
        let mut instance = create(&id, java, loader)?;
        instance.nome = format!("{} (nuova)", label(java, loader));
        save(&instance)?;
        let target = path_of(&id)?;
        for name in ["config", "resourcepacks", "shaderpacks", "options.txt", "servers.dat"] {
            copy_tree(&source.join(name), &target.join(name))?;
        }
        // Le mod si copiano solo tra istanze con lo stesso loader.
        let files = if previous.loader == loader { deps::compatible(&source.join("mods"), java) } else { Vec::new() };
        for file in files {
            copy_tree(&source.join("mods").join(&file), &target.join("mods").join(&file))?;
        }
        set_active(&id)?;
        Ok(id)
    })
    .await
    .map_err(|e| e.to_string())?
}
