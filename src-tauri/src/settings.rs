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
        text!(javaw, jvm_args, game_args, env, pre_launch, wrapper, post_exit);
        if o.xms_mb > 0 { c.xms_mb = o.xms_mb; }
        if o.xmx_mb > 0 { c.xmx_mb = o.xmx_mb; }
    }
    c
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
        let ver = if instance == "legacy" { 8 } else { 25 };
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
