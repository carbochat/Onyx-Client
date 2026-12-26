use super::{Fallback, InstallResult, Project, Target};
use crate::util::*;
use serde_json::{json, Value};
use std::{collections::HashSet, sync::OnceLock, time::Duration};

const API: &str = "https://api.modrinth.com/v2";
/// Famiglia Fabric utilizzabile per 1.8.9.
const FAMILY: [&str; 3] = ["ornithe", "legacy-fabric", "fabric"];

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

fn project(target: &Target, h: &Value, id: &str) -> Project {
    // La ricerca mette i loader in `categories`, la scheda progetto in `loaders`.
    let native = has(&h["categories"], target.loaders) || has(&h["loaders"], target.loaders);
    let legacy_on_new_java = target.java_major >= 17
        && has(&h["categories"], &["legacy-fabric", "fabric"])
        && !has(&h["categories"], &["ornithe"]);
    Project {
        id: text(&h[id]),
        title: text(&h["title"]),
        description: text(&h["description"]),
        author: text(&h["author"]),
        downloads: h["downloads"].as_u64().unwrap_or(0),
        check_loader: !native || legacy_on_new_java,
    }
}

pub async fn search(target: &Target, query: &str) -> Res<Vec<Project>> {
    let loaders: Vec<String> = target.loaders.iter().map(|l| format!("categories:{l}")).collect();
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
    if let Ok(id) = safe(query.trim()) {
        if let Ok(found) = get(&format!("/project/{id}"), &[]).await {
            let exact = project(target, &found, "id");
            results.retain(|p: &Project| p.id != exact.id);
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
    let mut loader_sets = vec![target.loaders];
    if target.java_major < 17 {
        loader_sets.push(&FAMILY[..]);
    }
    for loaders in loader_sets {
        let list = get(&path, &[("loaders", json!(loaders).to_string()), game.clone()]).await?;
        if let Some(v) = list.get(0) {
            return Ok(Some(v.clone()));
        }
    }
    Ok(None)
}

/// Ignorando il loader: ultima per 1.8.9, altrimenti ultima in assoluto.
async fn fallback(target: &Target, project: &str) -> Res<Fallback> {
    let list = get(&format!("/project/{}/version", safe(project)?), &[]).await?;
    let all = list.as_array().ok_or("Risposta Modrinth non valida")?;
    let v = all
        .iter()
        .find(|v| has(&v["game_versions"], &[target.game_version]))
        .or_else(|| all.first())
        .ok_or_else(|| format!("{project}: nessuna versione pubblicata"))?;
    let list_of = |k: &str| v[k].as_array().into_iter().flatten().map(text).collect();
    Ok(Fallback {
        version_id: text(&v["id"]),
        number: text(&v["version_number"]),
        game_versions: list_of("game_versions"),
        loaders: list_of("loaders"),
    })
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
        if !seen.insert(key.clone()) {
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
    match compatible(target, &id).await? {
        Some(version) => install_version(target, version).await,
        None => {
            let fallback = fallback(target, &id).await?;
            warn(
                "browser",
                &format!(
                    "{id}: nessuna versione compatibile con loader {:?}, Java {}; richiesta forzatura",
                    target.loaders, target.java_major
                ),
            );
            Ok(InstallResult { requires_force: true, fallback_version: Some(fallback), ..Default::default() })
        }
    }
}

pub async fn force(target: &Target, id: String, version_id: String) -> Res<InstallResult> {
    let version = get(&format!("/version/{}", safe(&version_id)?), &[]).await?;
    if target.java_major >= 17 && has(&version["loaders"], &["legacy-fabric", "fabric"]) {
        warn("browser", &format!("{id}: build legacy forzata con Java {}", target.java_major));
    }
    warn(
        "browser",
        &format!(
            "INSTALLAZIONE FORZATA di {id} versione {} (loader {}, Minecraft {}): potrebbe non caricarsi o causare crash",
            text(&version["version_number"]),
            version["loaders"],
            version["game_versions"]
        ),
    );
    install_version(target, version).await
}
