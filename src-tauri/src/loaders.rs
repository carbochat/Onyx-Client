//! Profili loader per 1.8.9: Legacy Fabric e Forge (Ornithe è in install.rs).
use crate::util::*;
use serde_json::{json, Value};
use std::{fs, io::Read, path::Path};

const FABRIC: &str = "https://meta.legacyfabric.net/v2/versions/loader/1.8.9";
const FORGE: &str = "1.8.9-11.15.1.2318-1.8.9";

fn valid_fabric(p: &Value) -> bool {
    p["mainClass"].as_str() == Some("net.fabricmc.loader.impl.launch.knot.KnotClient")
        && p["libraries"].as_array().is_some_and(|l| {
            let has = |part: &str| l.iter().any(|x| x["name"].as_str().is_some_and(|n| n.contains(part)));
            has("fabric-loader") && has("intermediary") && !has("ornithemc")
        })
}

pub fn legacy_fabric(onyx: &Path) -> Res<Value> {
    let path = onyx.join("versions").join("legacy-fabric-1.8.9").join("profile.json");
    if let Ok(v) = read_json(&path) {
        if valid_fabric(&v) {
            return Ok(v);
        }
    }
    let list = get_json(FABRIC)?;
    let list = list.as_array().ok_or("Risposta Legacy Fabric non valida")?;
    let loader = list
        .iter()
        .find(|v| v["loader"]["stable"] == true)
        .or_else(|| list.first())
        .and_then(|v| v["loader"]["version"].as_str())
        .ok_or("Nessun Fabric Loader per Legacy Fabric 1.8.9")?;
    let profile = get_json(&format!("{FABRIC}/{loader}/profile/json"))?;
    if !valid_fabric(&profile) {
        return Err("Profilo Legacy Fabric incompleto (KnotClient, loader o intermediary mancanti)".into());
    }
    mkdir(&onyx.join("versions").join("legacy-fabric-1.8.9"))?;
    fs::write(&path, profile.to_string()).map_err(|e| err("Impossibile scrivere", &path, e))?;
    Ok(profile)
}

/// Legge l'installer ufficiale: profilo di avvio più il jar universale nelle librerie.
pub fn forge(onyx: &Path) -> Res<Value> {
    let file = format!("forge-{FORGE}-installer.jar");
    let installer = onyx.join("versions").join("forge-1.8.9").join(&file);
    if !intact(&installer) {
        download(&format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{FORGE}/{file}"), &installer, None)?;
    }
    let open = fs::File::open(&installer).map_err(|e| err("Impossibile aprire", &installer, e))?;
    let mut zip = zip::ZipArchive::new(open).map_err(|e| err("Installer Forge corrotto", &installer, e))?;
    let mut text = String::new();
    zip.by_name("install_profile.json")
        .map_err(|e| e.to_string())?
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    let profile: Value = serde_json::from_str(&text).map_err(|e| format!("install_profile.json: {e}"))?;
    let universal = profile["install"]["filePath"].as_str().ok_or("Installer Forge: filePath mancante")?;
    let jar = join(&onyx.join("libraries"), &format!("net/minecraftforge/forge/{FORGE}/forge-{FORGE}.jar"))?;
    if !intact(&jar) {
        if let Some(dir) = jar.parent() {
            mkdir(dir)?;
        }
        let mut entry = zip.by_name(universal).map_err(|e| e.to_string())?;
        let mut out = fs::File::create(&jar).map_err(|e| err("Impossibile scrivere", &jar, e))?;
        std::io::copy(&mut entry, &mut out).map_err(|e| err("Impossibile scrivere", &jar, e))?;
    }
    let info = &profile["versionInfo"];
    let mut libraries = info["libraries"].as_array().cloned().ok_or("Installer Forge: librerie mancanti")?;
    for lib in &mut libraries {
        if let Some(url) = lib["url"].as_str() {
            let url = url.replace("http://files.minecraftforge.net/maven/", "https://maven.minecraftforge.net/");
            lib["url"] = json!(url);
        }
    }
    let tweak = info["minecraftArguments"]
        .as_str()
        .and_then(|a| a.split_whitespace().skip_while(|w| *w != "--tweakClass").nth(1))
        .ok_or("Installer Forge: tweakClass mancante")?;
    Ok(json!({ "mainClass": info["mainClass"], "libraries": libraries, "arguments": { "game": ["--tweakClass", tweak] } }))
}
