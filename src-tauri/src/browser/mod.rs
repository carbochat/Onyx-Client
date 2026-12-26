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

pub struct Target {
    pub game_version: &'static str,
    pub loaders: &'static [&'static str],
    pub mods: PathBuf,
}

fn target(instance: &str) -> Res<Target> {
    let (loaders, dir): (&[&str], _) = match instance {
        "legacy" => (&["legacy-fabric", "fabric"], "mods-legacy"),
        _ => (&["ornithe"], "mods"),
    };
    Ok(Target { game_version: "1.8.9", loaders, mods: onyx_dir()?.join(dir) })
}

#[tauri::command]
pub async fn search_mods(provider: Provider, instance: String, query: String) -> Res<Vec<Project>> {
    let target = target(&instance)?;
    match provider {
        Provider::Modrinth => modrinth::search(&target, &query).await,
    }
}

/// Restituisce i file installati, dipendenze obbligatorie comprese.
#[tauri::command]
pub async fn install_mod(provider: Provider, instance: String, id: String) -> Res<Vec<String>> {
    let target = target(&instance)?;
    mkdir(&target.mods)?;
    match provider {
        Provider::Modrinth => modrinth::install(&target, id).await,
    }
    .inspect(|files| log("browser", &format!("cartella={} installati: {}", target.mods.display(), files.join(", "))))
    .inspect_err(|e| log("browser", e))
}
