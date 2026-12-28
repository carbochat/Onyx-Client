//! Istanze isolate in .onyx/instances/<id>. `dir()` è l'unico percorso attivo usato dal launcher.
use crate::util::*;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const SUBDIRS: [&str; 5] = ["mods", "config", "logs", "resourcepacks", "shaderpacks"];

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

const FLAGS: &str = "-Djava.net.preferIPv4Stack=true";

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

fn label(loader: &str) -> String {
    format!("1.8.9 {} · Java 8", if loader == "forge" { "Forge" } else { "Legacy Fabric" })
}

fn create(id: &str, loader: &str) -> Res<Instance> {
    let instance = Instance {
        id: id.into(),
        nome: label(loader),
        loader: loader.into(),
        java_version: 8,
        java_path: String::new(),
        jvm_flags: FLAGS.into(),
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
    load(saved.trim())
        .ok()
        .filter(|i| i.java_version == 8)
        .map_or_else(|| load("java-8"), Ok)
}

pub fn dir() -> Res<PathBuf> {
    path_of(&active()?.id)
}

/// Crea l'istanza Java 8 e vi porta mondi, server e opzioni delle versioni precedenti.
pub fn setup() -> Res<()> {
    let onyx = onyx_dir()?;
    let target = path_of("java-8")?;
    match load("java-8") {
        Err(_) => {
            create("java-8", "legacy-fabric")?;
        }
        Ok(mut i) if i.loader == "ornithe" => {
            i.loader = "legacy-fabric".into();
            i.nome = label("legacy-fabric");
            save(&i)?;
        }
        Ok(_) => {}
    }
    let marker = target.join("dati-importati");
    if marker.exists() {
        return Ok(());
    }
    // Copia, non sposta: i dati originali restano dove sono. Le mod Ornithe non vengono copiate.
    for source in [path_of("java-25")?, onyx] {
        for name in ["saves", "resourcepacks", "screenshots", "options.txt", "servers.dat"] {
            let (from, to) = (source.join(name), target.join(name));
            let empty = !to.exists() || fs::read_dir(&to).is_ok_and(|mut d| d.next().is_none());
            if from.exists() && empty {
                if let Err(e) = copy_tree(&from, &to) {
                    warn("istanze", &e);
                }
            }
        }
    }
    fs::write(&marker, "").map_err(|e| err("Impossibile salvare", &marker, e))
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
        // Le vecchie istanze Java 17/25 restano su disco ma non sono più usabili.
        .filter(|i| i.java_version == 8 && i.loader != "ornithe")
        .collect();
    list.sort_by_key(|i| (i.created_at, i.id.clone()));
    Ok(Overview { active: active()?.id, list })
}

#[tauri::command]
pub fn select_instance(id: String) -> Res<()> {
    load(&id)?;
    set_active(&id)
}

/// Nuova cartella separata; le mod si copiano solo tra istanze con lo stesso loader.
#[tauri::command]
pub async fn clone_instance(forge: bool) -> Res<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let previous = active()?;
        let source = dir()?;
        let loader = if forge { "forge" } else { "legacy-fabric" };
        let prefix = if forge { "forge" } else { "java-8" };
        let id = (2..).map(|n| format!("{prefix}-{n}")).find(|id| load(id).is_err()).ok_or("Troppe istanze")?;
        create(&id, loader)?;
        let target = path_of(&id)?;
        for name in ["config", "resourcepacks", "options.txt", "servers.dat"] {
            copy_tree(&source.join(name), &target.join(name))?;
        }
        if previous.loader == loader {
            copy_tree(&source.join("mods"), &target.join("mods"))?;
        }
        set_active(&id)?;
        Ok(id)
    })
    .await
    .map_err(|e| e.to_string())?
}
