use super::{InstallResult, Project, Target};
use crate::util::*;
use serde_json::{json, Value};
use std::{collections::HashSet, sync::OnceLock, time::Duration};

const API: &str = "https://api.modrinth.com/v2";
async fn get(path: &str, query: &[(&str, String)]) -> Res<Value> {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    let client = CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent("OnyxClient/0.7 (com.onyx.client)")
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_default()
    });
    let fail = |e: reqwest::Error| {
        warn("browser", &format!("{path}: {e}"));
        format!("Modrinth non raggiungibile: {e}")
    };
    let response = client.get(format!("{API}{path}")).query(query).send().await.map_err(fail)?;
    response.error_for_status().map_err(fail)?.json().await.map_err(fail)
}

fn has(list: &Value, names: &[&str]) -> bool {
    list.as_array().into_iter().flatten().any(|v| v.as_str().is_some_and(|s| names.contains(&s)))
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn project(h: &Value, id: &str) -> Project {
    Project {
        id: text(&h[id]),
        title: text(&h["title"]),
        description: text(&h["description"]),
        author: text(&h["author"]),
        downloads: h["downloads"].as_u64().unwrap_or(0),
        icon: text(&h["icon_url"]),
    }
}

pub async fn search(target: &Target, query: &str) -> Res<Vec<Project>> {
    let loaders: Vec<String> = target.loaders.iter().map(|l| format!("categories:{l}")).collect();
    // Solo mod del loader dell'istanza per 1.8.9, senza ripieghi.
    let facets = json!([["project_type:mod"], [format!("versions:{}", target.game_version)], loaders]);
    let found = get("/search", &[("query", query.into()), ("facets", facets.to_string()), ("limit", "30".into())]).await?;
    let mut results: Vec<Project> = found["hits"].as_array().into_iter().flatten().map(|h| project(h, "project_id")).collect();
    // Ricerca diretta per id o slug, con gli stessi requisiti.
    if let Ok(id) = safe(query.trim()) {
        let found = get("/projects", &[("ids", json!([id]).to_string())]).await.unwrap_or_default();
        let exact = found.get(0).filter(|f| has(&f["game_versions"], &[target.game_version]) && has(&f["loaders"], target.loaders));
        if let Some(found) = exact {
            let exact = project(found, "id");
            results.retain(|p| p.id != exact.id);
            results.insert(0, exact);
        }
    }
    Ok(results)
}

/// Gli id finiscono nel percorso dell'URL.
fn safe(id: &str) -> Res<&str> {
    let ok = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    ok.then_some(id).ok_or_else(|| format!("Id non valido: {id}"))
}

/// Versione più recente per 1.8.9 con un loader della famiglia Fabric.
async fn compatible(target: &Target, project: &str) -> Res<Option<Value>> {
    let path = format!("/project/{}/version", safe(project)?);
    let game = ("game_versions", json!([target.game_version]).to_string());
    let list = get(&path, &[("loaders", json!(target.loaders).to_string()), game]).await?;
    Ok(list.get(0).cloned())
}

/// Scarica il .jar primario. `None` se era già presente e attivo.
async fn fetch_jar(target: &Target, version: &Value) -> Res<Option<String>> {
    let files = version["files"].as_array().ok_or("Risposta Modrinth non valida")?;
    let file = files.iter().find(|f| f["primary"] == true).or_else(|| files.first()).ok_or("Versione senza file")?;
    let name = file["filename"]
        .as_str()
        .filter(|n| n.ends_with(".jar") && !n.contains(['/', '\\']))
        .ok_or("Il file primario non è un .jar")?
        .to_string();
    let dest = join(&target.mods, &name)?;
    if dest.exists() {
        return Ok(None);
    }
    // Chi installa vuole la mod attiva.
    let off = target.mods.join(format!("{name}.disabled"));
    if off.exists() {
        std::fs::rename(&off, &dest).map_err(|e| err("Impossibile riattivare", &off, e))?;
        return Ok(Some(name));
    }
    let url = file["url"].as_str().ok_or("File senza URL")?.to_string();
    let hash = file["hashes"]["sha512"].as_str().map(String::from);
    tauri::async_runtime::spawn_blocking(move || download(&url, &dest, hash.as_deref()))
        .await
        .map_err(|e| e.to_string())??;
    let dest = target.mods.join(&name);
    if !intact(&dest) {
        let _ = std::fs::remove_file(&dest);
        return Err(format!("{name}: file .jar corrotto, riprova"));
    }
    Ok(Some(name))
}

type Dependency = (Option<String>, Option<String>);

fn required(version: &Value) -> Vec<Dependency> {
    version["dependencies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| d["dependency_type"] == "required")
        .map(|d| (d["project_id"].as_str().map(String::from), d["version_id"].as_str().map(String::from)))
        .collect()
}

/// Installa la mod principale e le dipendenze; una dipendenza mancante non ferma la coda.
async fn install_version(target: &Target, main: Value) -> Res<InstallResult> {
    let mut result = InstallResult::default();
    result.installed.extend(fetch_jar(target, &main).await?);
    let mut queue = required(&main);
    let mut seen: HashSet<String> = main["project_id"].as_str().map(String::from).into_iter().collect();
    while let Some((project, version)) = queue.pop() {
        let Some(key) = project.clone().or_else(|| version.clone()) else { continue };
        if key.to_lowercase().contains("axolotl") || !seen.insert(key.clone()) {
            continue;
        }
        let found = match (&project, &version) {
            (Some(p), _) => compatible(target, p).await,
            (None, Some(v)) => match safe(v) {
                Ok(v) => get(&format!("/version/{v}"), &[]).await.map(Some),
                Err(e) => Err(e),
            },
            _ => Ok(None),
        };
        let outcome = match found {
            Ok(Some(v)) => {
                queue.extend(required(&v));
                fetch_jar(target, &v).await
            }
            Ok(None) => Err("nessuna versione 1.8.9 compatibile".into()),
            Err(e) => Err(e),
        };
        match outcome {
            Ok(name) => result.installed.extend(name),
            Err(e) => {
                warn("browser", &format!("dipendenza {key} non installata: {e}"));
                result.missing.push(key);
            }
        }
    }
    Ok(result)
}

pub async fn install(target: &Target, id: String) -> Res<InstallResult> {
    let version = compatible(target, &id).await?.ok_or_else(|| format!("Nessuna versione 1.8.9 compatibile per {id}"))?;
    let result = install_version(target, version).await?;
    // La versione di Java si conosce solo dal file: se non va bene viene tolto subito.
    let loader = if target.loaders.contains(&"forge") { "forge" } else { "legacy-fabric" };
    let bad: Vec<(String, String)> = crate::deps::incompatible(&target.mods, 8, loader)
        .into_iter()
        .filter(|(file, _)| result.installed.contains(file))
        .collect();
    if let Some((file, reason)) = bad.first() {
        let message = format!("{file}: {reason}. Non installata");
        for name in &result.installed {
            let _ = std::fs::remove_file(target.mods.join(name));
        }
        return Err(message);
    }
    Ok(result)
}
