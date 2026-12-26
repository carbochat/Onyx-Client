use super::{Project, Target};
use crate::util::*;
use serde_json::{json, Value};
use std::{collections::HashSet, sync::OnceLock, time::Duration};

const API: &str = "https://api.modrinth.com/v2";

async fn get(path: &str, query: &[(&str, String)]) -> Res<Value> {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    let client = CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent("OnyxClient/0.6 (com.onyx.client)")
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_default()
    });
    let fail = |e: reqwest::Error| {
        log("browser", &format!("{path}: {e}"));
        format!("Modrinth non raggiungibile: {e}")
    };
    let response = client.get(format!("{API}{path}")).query(query).send().await.map_err(fail)?;
    response.error_for_status().map_err(fail)?.json().await.map_err(fail)
}

/// Famiglia Fabric utilizzabile per 1.8.9.
const FAMILY: [&str; 3] = ["ornithe", "legacy-fabric", "fabric"];

fn has(list: &Value, names: &[&str]) -> bool {
    list.as_array().into_iter().flatten().any(|v| v.as_str().is_some_and(|s| names.contains(&s)))
}

fn project(target: &Target, h: &Value, id: &str) -> Project {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    // La ricerca mette i loader in `categories`, la scheda progetto in `loaders`.
    let native = has(&h["categories"], target.loaders) || has(&h["loaders"], target.loaders);
    Project {
        id: text(&h[id]),
        title: text(&h["title"]),
        description: text(&h["description"]),
        author: text(&h["author"]),
        downloads: h["downloads"].as_u64().unwrap_or(0),
        check_loader: !native,
    }
}

pub async fn search(target: &Target, query: &str) -> Res<Vec<Project>> {
    let loaders: Vec<String> = FAMILY.iter().map(|l| format!("categories:{l}")).collect();
    let base = json!([["project_type:mod"], [format!("versions:{}", target.game_version)]]);
    let mut strict = base.clone();
    if let Some(a) = strict.as_array_mut() {
        a.push(json!(loaders));
    }
    let mut results = Vec::new();
    // Secondo giro senza filtro loader solo se il primo è vuoto.
    for facets in [strict, base] {
        let found = get("/search", &[("query", query.into()), ("facets", facets.to_string()), ("limit", "30".into())]).await?;
        results = found["hits"].as_array().into_iter().flatten().map(|h| project(target, h, "project_id")).collect();
        if !results.is_empty() {
            break;
        }
    }
    // Ricerca diretta per id o slug (es. Ha28R6CL).
    let query = query.trim();
    if let Ok(id) = safe(query) {
        if let Ok(found) = get(&format!("/project/{id}"), &[]).await {
            let exact = project(target, &found, "id");
            results.retain(|p: &Project| p.id != exact.id);
            results.insert(0, exact);
        }
    }
    Ok(results)
}

/// Loader dell'istanza, poi famiglia Fabric, poi qualsiasi versione non Forge.
async fn best_version(target: &Target, project: &str) -> Res<Value> {
    let path = format!("/project/{}/version", safe(project)?);
    let game = ("game_versions", json!([target.game_version]).to_string());
    for loaders in [target.loaders, &FAMILY[..]] {
        let list = get(&path, &[("loaders", json!(loaders).to_string()), game.clone()]).await?;
        if let Some(v) = list.get(0) {
            return Ok(v.clone());
        }
    }
    let list = get(&path, &[game]).await?;
    let version = list
        .as_array()
        .into_iter()
        .flatten()
        .find(|v| !has(&v["loaders"], &["forge", "neoforge"]))
        .cloned()
        .ok_or_else(|| format!("{project}: nessuna versione 1.8.9 compatibile con Fabric/Ornithe (solo Forge o assente)"))?;
    warn("browser", &format!("{project}: loader non dichiarato come compatibile, verificare"));
    Ok(version)
}

/// Gli id finiscono nel percorso dell'URL.
fn safe(id: &str) -> Res<&str> {
    let ok = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    ok.then_some(id).ok_or_else(|| format!("Id non valido: {id}"))
}

pub async fn install(target: &Target, id: String) -> Res<Vec<String>> {
    // (progetto, versione esatta se la dipendenza non indica il progetto)
    let mut queue = vec![(Some(id), None::<String>)];
    let mut seen = HashSet::new();
    let mut plan = Vec::new();
    while let Some((project, version)) = queue.pop() {
        let found = match (&project, &version) {
            (Some(p), _) if seen.insert(p.clone()) => best_version(target, p).await?,
            (None, Some(v)) if seen.insert(v.clone()) => get(&format!("/version/{}", safe(v)?), &[]).await?,
            _ => continue,
        };
        for dep in found["dependencies"].as_array().into_iter().flatten() {
            if dep["dependency_type"] == "required" {
                let field = |k: &str| dep[k].as_str().map(String::from);
                queue.push((field("project_id"), field("version_id")));
            }
        }
        let files = found["files"].as_array().ok_or("Risposta Modrinth non valida")?;
        let file = files.iter().find(|f| f["primary"] == true).or_else(|| files.first()).ok_or("Versione senza file")?;
        let name = file["filename"].as_str().filter(|n| n.ends_with(".jar") && !n.contains('/')).ok_or("File non .jar")?;
        let url = file["url"].as_str().ok_or("File senza URL")?;
        plan.push((name.to_string(), url.to_string(), file["hashes"]["sha512"].as_str().map(String::from)));
    }
    // Scarica solo quando tutte le dipendenze sono risolte; prima le dipendenze.
    let mut installed = Vec::new();
    for (name, url, hash) in plan.into_iter().rev() {
        let dest = join(&target.mods, &name)?;
        if dest.exists() {
            continue;
        }
        // Chi installa vuole la mod attiva.
        let off = target.mods.join(format!("{name}.disabled"));
        if off.exists() {
            std::fs::rename(&off, &dest).map_err(|e| err("Impossibile riattivare", &off, e))?;
            installed.push(name);
            continue;
        }
        tauri::async_runtime::spawn_blocking(move || download(&url, &dest, hash.as_deref()))
            .await
            .map_err(|e| e.to_string())??;
        installed.push(name);
    }
    Ok(installed)
}
