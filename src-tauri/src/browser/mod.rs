//! Mod browser. Per aggiungere CurseForge: nuovo modulo e nuova variante di `Provider`.
mod modrinth;

use crate::util::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Modrinth,
}

#[derive(Serialize)]
pub struct Project {
    pub id: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub downloads: u64,
    /// La mod non dichiara il loader dell'istanza.
    pub check_loader: bool,
}

#[derive(Serialize)]
pub struct Fallback {
    pub version_id: String,
    pub number: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
}

#[derive(Serialize, Default)]
pub struct InstallResult {
    pub installed: Vec<String>,
    pub missing: Vec<String>,
    pub requires_force: bool,
    pub fallback_version: Option<Fallback>,
}

pub struct Target {
    pub game_version: &'static str,
    pub loaders: &'static [&'static str],
    pub java_major: u32,
    pub mods: PathBuf,
}

fn target(instance: &str, java_major: u32) -> Res<Target> {
    let (loaders, dir): (&[&str], _) = match instance {
        "legacy" | "legacy-fabric" => (&["legacy-fabric", "fabric"], "mods-legacy"),
        "fabric" => (&["fabric", "legacy-fabric"], "mods-legacy"),
        "vanilla" => (&["ornithe", "legacy-fabric", "fabric"], "mods"),
        _ => (&["ornithe"], "mods"),
    };
    Ok(Target { game_version: "1.8.9", loaders, java_major, mods: onyx_dir()?.join(dir) })
}

#[tauri::command]
pub async fn search_mods(provider: Provider, instance: String, java_major: u32, query: String) -> Res<Vec<Project>> {
    let target = target(&instance, java_major)?;
    match provider {
        Provider::Modrinth => modrinth::search(&target, &query).await,
    }
}

fn report(target: &Target, result: Res<InstallResult>) -> Res<InstallResult> {
    result
        .inspect(|r| log("browser", &format!("cartella={} installati: {}", target.mods.display(), r.installed.join(", "))))
        .inspect_err(|e| error("browser", e))
}

#[tauri::command]
pub async fn install_mod(provider: Provider, instance: String, java_major: u32, id: String) -> Res<InstallResult> {
    let target = target(&instance, java_major)?;
    mkdir(&target.mods)?;
    let result = match provider {
        Provider::Modrinth => modrinth::install(&target, id).await,
    };
    report(&target, result)
}

#[tauri::command]
pub async fn force_install_mod(provider: Provider, instance: String, java_major: u32, id: String, version_id: String) -> Res<InstallResult> {
    let target = target(&instance, java_major)?;
    mkdir(&target.mods)?;
    let result = match provider {
        Provider::Modrinth => modrinth::force(&target, id, version_id).await,
    };
    report(&target, result)
}
