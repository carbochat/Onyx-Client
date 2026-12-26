//! settings.json: configurazione globale più override per istanza (campo vuoto o 0 = eredita).
use crate::{java, util::*};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::Path, process::Command};

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Config {
    pub xms_mb: u32,
    pub xmx_mb: u32,
    pub javaw: String,
    pub java_mode: String,
    pub jvm_args: String,
    pub game_args: String,
    pub env: String,
    pub pre_launch: String,
    pub wrapper: String,
    pub post_exit: String,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub lang: String,
    pub global: Config,
    pub instances: BTreeMap<String, Config>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { lang: "it".into(), global: Config::default(), instances: BTreeMap::new() }
    }
}

pub fn load() -> Settings {
    onyx_dir().ok().and_then(|d| read_json(&d.join("settings.json")).ok())
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

pub fn effective(instance: &str) -> Config {
    let mut s = load();
    let mut c = s.global;
    if let Some(o) = s.instances.remove(instance) {
        macro_rules! text { ($($f:ident),*) => { $(if !o.$f.trim().is_empty() { c.$f = o.$f; })* } }
        text!(javaw, java_mode, jvm_args, game_args, env, pre_launch, wrapper, post_exit);
        if o.xms_mb > 0 { c.xms_mb = o.xms_mb; }
        if o.xmx_mb > 0 { c.xmx_mb = o.xmx_mb; }
    }
    c
}

#[derive(Serialize)]
pub struct RuntimeInfo {
    pub java_path: String,
    pub java_major: u32,
    pub loader: String,
    pub loader_ready: bool,
    pub warning: String,
}

pub struct Selection {
    pub config: Config,
    pub java_path: String,
    pub java_major: u32,
    pub manual: bool,
    pub profile: &'static str,
}

fn profile_for(major: u32) -> &'static str {
    if major == 8 { "legacy" } else { "ornithe" }
}

fn requested_major(mode: &str) -> Res<Option<u32>> {
    match mode {
        "auto" | "" => Ok(Some(25)),
        "manual" => Ok(None),
        value => value.parse::<u32>().ok().filter(|v| matches!(v, 8 | 17 | 21 | 25))
            .map(Some).ok_or_else(|| format!("Modalità Java non valida: {value}")),
    }
}

/// Risolve runtime e configurazione per il profilo attivo senza installare Java.
pub fn select_runtime(mode: &str, play_java: &str) -> Res<Selection> {
    let automatic = mode == "auto" || mode.is_empty();
    let mut selected_mode = mode.to_string();
    let mut profile = if requested_major(mode)? == Some(8) { "legacy" } else { "ornithe" };
    for _ in 0..3 {
        let config = effective(profile);
        if automatic && !config.java_mode.trim().is_empty() {
            selected_mode = config.java_mode.clone();
        }
        let desired = requested_major(&selected_mode)?;
        let path = (if selected_mode == "manual" && !play_java.trim().is_empty() {
            play_java.trim()
        } else if config.javaw.trim().is_empty() {
            play_java.trim()
        } else {
            config.javaw.trim()
        }).to_string();
        let java_major = if !path.is_empty() {
            java::inspect(Path::new(&path)).ok_or_else(|| format!("Impossibile rilevare la versione Java da: {path}"))?
        } else {
            desired.ok_or_else(|| "La modalità manuale richiede un javaw.exe".to_string())?
        };
        let detected_profile = profile_for(java_major);
        if detected_profile == profile {
            return Ok(Selection {
                config,
                java_path: path,
                java_major,
                manual: selected_mode == "manual",
                profile,
            });
        }
        profile = detected_profile;
    }
    Err("La configurazione Java dell'istanza non converge su un runtime".into())
}

#[tauri::command]
pub async fn runtime_info(java_mode: String, java_path: String) -> Res<RuntimeInfo> {
    tauri::async_runtime::spawn_blocking(move || {
        let selection = select_runtime(&java_mode, &java_path)?;
        let onyx = onyx_dir()?;
        let (loader, profile_path) = if selection.profile == "legacy" {
            ("legacy-fabric", onyx.join("versions/legacy-fabric-1.8.9/profile.json"))
        } else {
            ("ornithe", onyx.join("versions/ornithe-1.8.9/profile.json"))
        };
        let loader_ready = read_json(&profile_path).is_ok_and(|v| {
            v["mainClass"].as_str().is_some_and(|s| s.contains("Knot")) && v["libraries"].is_array()
        });
        let warning = if selection.java_major >= 17 && loader == "legacy-fabric" {
            "Java 17+ può essere incompatibile con mod legacy".into()
        } else if !loader_ready {
            "VANILLA (nessun modloader installato)".into()
        } else {
            String::new()
        };
        Ok(RuntimeInfo {
            java_path: selection.java_path,
            java_major: selection.java_major,
            loader: loader.into(),
            loader_ready,
            warning,
        })
    }).await.map_err(|e| e.to_string())?
}

/// Divide una riga in argomenti; le virgolette doppie raggruppano gli spazi.
pub fn split_args(line: &str) -> Vec<String> {
    let (mut out, mut word, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    for c in line.chars() {
        match c {
            '"' => { quoted = !quoted; any = true; }
            c if c.is_whitespace() && !quoted => {
                if any { out.push(std::mem::take(&mut word)); any = false; }
            }
            c => { word.push(c); any = true; }
        }
    }
    if any { out.push(word); }
    out
}

pub fn env_pairs(text: &str) -> Vec<(&str, &str)> {
    text.lines()
        .filter_map(|l| l.trim().split_once('='))
        .filter(|(k, v)| !k.trim().is_empty() && !k.contains('\0') && !v.contains('\0'))
        .map(|(k, v)| (k.trim(), v))
        .collect()
}

/// Comando utente eseguito dalla shell di sistema.
pub fn shell(line: &str, dir: &Path, env: &str) -> Command {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("cmd");
        c.arg("/C").raw_arg(line).creation_flags(0x0800_0000);
        c
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = Command::new("sh");
        c.args(["-c", line]);
        c
    };
    cmd.current_dir(dir).envs(env_pairs(env));
    cmd
}

#[tauri::command]
pub fn get_settings() -> Settings {
    load()
}

#[tauri::command]
pub fn save_settings(settings: Settings) -> Res<()> {
    let dir = onyx_dir()?;
    mkdir(&dir)?;
    let (path, temp) = (dir.join("settings.json"), dir.join("settings.json.tmp"));
    let body = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    fs::write(&temp, body).and_then(|_| fs::rename(&temp, &path)).map_err(|e| err("Impossibile salvare", &path, e))
}

fn size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else { return 0 };
    if meta.is_dir() {
        fs::read_dir(path).into_iter().flatten().flatten().map(|e| size(&e.path())).sum()
    } else {
        meta.len()
    }
}

const CACHE: [&str; 3] = [".fabric", "natives", "launcher.old.log"];

#[tauri::command]
pub async fn storage_info() -> Res<Value> {
    tauri::async_runtime::spawn_blocking(|| {
        let root = onyx_dir()?;
        let row = |name: &str, path: std::path::PathBuf| json!({ "name": name, "path": path.to_string_lossy(), "bytes": size(&path) });
        let cache: u64 = CACHE.iter().map(|c| size(&root.join(c))).sum();
        Ok(json!({
            "rows": [row("data", root.clone()), row("ornithe", root.join("mods")), row("legacy", root.join("mods-legacy")), row("java", root.join("runtimes"))],
            "cache": cache
        }))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn clear_cache() -> Res<()> {
    let root = onyx_dir()?;
    for name in CACHE {
        let path = root.join(name);
        let result = if path.is_dir() { fs::remove_dir_all(&path) } else if path.exists() { fs::remove_file(&path) } else { Ok(()) };
        result.map_err(|e| err("Cache in uso (chiudi il gioco):", &path, e))?;
    }
    Ok(())
}

#[tauri::command]
pub async fn detect_java(instance: String) -> Res<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ver = if matches!(instance.as_str(), "legacy" | "legacy-fabric" | "fabric") { 8 } else { 25 };
        java::find(ver, &data_dir()?.join(".minecraft"), &onyx_dir()?)
            .map(|p| p.to_string_lossy().into_owned())
            .ok_or_else(|| format!("Java {ver} non trovato: verrà scaricato all'avvio"))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    #[test]
    fn args() {
        assert_eq!(super::split_args(r#"-Da=1  "-Db=x y" """#), ["-Da=1", "-Db=x y", ""]);
        assert_eq!(super::env_pairs("A=1\nbad\n B =c=d"), [("A", "1"), ("B", "c=d")]);
    }
}
