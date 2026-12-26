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

pub async fn search(target: &Target, query: &str) -> Res<Vec<Project>> {
    let loaders: Vec<String> = target.loaders.iter().map(|l| format!("categories:{l}")).collect();
    let facets = json!([["project_type:mod"], [format!("versions:{}", target.game_version)], loaders]);
    let found = get("/search", &[("query", query.into()), ("facets", facets.to_string()), ("limit", "30".into())]).await?;
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    Ok(found["hits"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|h| Project {
            id: text(&h["project_id"]),
            title: text(&h["title"]),
            description: text(&h["description"]),
            author: text(&h["author"]),
            downloads: h["downloads"].as_u64().unwrap_or(0),
        })
        .collect())
}

/// Gli id finiscono nel percorso dell'URL.
fn safe(id: &str) -> Res<&str> {
    let ok = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    ok.then_some(id).ok_or_else(|| format!("Id non valido: {id}"))
}

pub async fn install(target: &Target, id: String) -> Res<Vec<String>> {
    let filters = [
        ("loaders", json!(target.loaders).to_string()),
        ("game_versions", json!([target.game_version]).to_string()),
    ];
    // (progetto, versione esatta se la dipendenza non indica il progetto)
    let mut queue = vec![(Some(id), None::<String>)];
    let mut seen = HashSet::new();
    let mut plan = Vec::new();
    while let Some((project, version)) = queue.pop() {
        let found = match (&project, &version) {
            (Some(p), _) if seen.insert(p.clone()) => {
                let list = get(&format!("/project/{}/version", safe(p)?), &filters).await?;
                list.get(0).cloned().ok_or_else(|| format!("Nessuna versione compatibile per {p}"))?
            }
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
        if dest.exists() || target.mods.join(format!("{name}.disabled")).exists() {
            continue;
        }
        tauri::async_runtime::spawn_blocking(move || download(&url, &dest, hash.as_deref()))
            .await
            .map_err(|e| e.to_string())??;
        installed.push(name);
    }
    Ok(installed)
}
