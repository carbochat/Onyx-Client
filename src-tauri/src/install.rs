use crate::{deps, preset, util::*};
use serde_json::Value;
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

const MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const FABRIC: &str = "https://meta.legacyfabric.net/v2/versions/loader/1.8.9";
const ORNITHE: &str = "https://meta.ornithemc.net/v3/versions/gen2";
const ORNITHE_LOADER: &str = "0.20.1";
const RESOURCES: &str = "https://resources.download.minecraft.net";
const DEFAULT_MODS: [&str; 3] = ["legacy-fabric-api", "phosphor-legacy", "legacyvanillafix"];
const OS: &str = if cfg!(windows) { "windows" } else if cfg!(target_os = "macos") { "osx" } else { "linux" };

pub type Status<'a> = &'a (dyn Fn(&str) + Sync);

pub struct Game {
    pub classpath: Vec<PathBuf>,
    pub natives: PathBuf,
    pub assets: PathBuf,
    pub main_class: String,
    pub jvm_args: Vec<String>,
    pub game_args: Vec<String>,
}

fn allowed(lib: &Value) -> bool {
    let Some(rules) = lib["rules"].as_array() else { return true };
    let mut ok = false;
    for r in rules {
        if r["os"]["name"].as_str().map_or(true, |n| n == OS) {
            ok = r["action"] == "allow";
        }
    }
    ok
}

fn extract_natives(jar: &Path, dest: &Path) -> Res<()> {
    let file = fs::File::open(jar).map_err(|e| err("Impossibile aprire", jar, e))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| err("Jar corrotto", jar, e))?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| err("Jar corrotto", jar, e))?;
        let name = entry.name().to_string();
        if name.contains(['/', '\\']) || ![".dll", ".so", ".dylib", ".jnilib"].iter().any(|x| name.ends_with(x)) {
            continue;
        }
        let out = dest.join(&name);
        match fs::File::create(&out) {
            Ok(mut f) => {
                std::io::copy(&mut entry, &mut f).map_err(|e| err("Scrittura fallita", &out, e))?;
            }
            // DLL in uso da un'istanza aperta.
            Err(_) if out.is_file() => {}
            Err(e) => return Err(err("Scrittura fallita", &out, e)),
        }
    }
    Ok(())
}

/// Risolve una libreria (formato Mojang o Fabric). `seen` dà priorità al primo profilo.
fn library(
    lib: &Value,
    roots: &[PathBuf],
    seen: &mut HashSet<(String, bool)>,
    classpath: &mut Vec<PathBuf>,
    natives: &Path,
) -> Res<()> {
    if !allowed(lib) {
        return Ok(());
    }
    let name = lib["name"].as_str().ok_or("Libreria senza nome")?;
    let parts: Vec<&str> = name.split(':').collect();
    if parts.len() < 3 {
        return Err(format!("Libreria non valida: {name}"));
    }
    let (group, artifact, version) = (parts[0], parts[1], parts[2]);
    let arch = if cfg!(target_pointer_width = "64") { "64" } else { "32" };

    let mapped = lib["natives"][OS].as_str().map(|c| c.replace("${arch}", arch));
    if lib["natives"].is_object() && mapped.is_none() {
        return Ok(());
    }
    let classifier = mapped
        .or_else(|| parts.get(3).map(|c| c.to_string()))
        .or_else(|| ["lwjgl-platform", "jinput-platform"].contains(&artifact).then(|| format!("natives-{OS}")));
    let native = classifier.as_deref().is_some_and(|c| c.starts_with("natives"));
    if native && !classifier.as_deref().is_some_and(|c| c.contains(OS)) {
        return Ok(());
    }
    if !seen.insert((format!("{group}:{artifact}"), native)) {
        return Ok(());
    }

    let info = match &classifier {
        Some(c) => &lib["downloads"]["classifiers"][c.as_str()],
        None => &lib["downloads"]["artifact"],
    };
    let suffix = classifier.as_ref().map(|c| format!("-{c}")).unwrap_or_default();
    let maven = format!("{}/{artifact}/{version}/{artifact}-{version}{suffix}.jar", group.replace('.', "/"));
    let rel = info["path"].as_str().unwrap_or(&maven);
    let base = lib["url"].as_str().unwrap_or("https://libraries.minecraft.net/");
    let url = info["url"]
        .as_str()
        .map(String::from)
        .unwrap_or_else(|| format!("{}/{rel}", base.trim_end_matches('/')));
    let sha1 = info["sha1"].as_str().or_else(|| lib["sha1"].as_str().filter(|_| classifier.is_none()));
    let lib_roots: Vec<PathBuf> = roots.iter().map(|r| r.join("libraries")).collect();
    let size = info["size"].as_u64();
    // Se il repository del profilo fallisce si prova quello Mojang.
    let path = fetch(&lib_roots, rel, &url, sha1, size)
        .or_else(|e| fetch(&lib_roots, rel, &format!("https://libraries.minecraft.net/{rel}"), sha1, size).map_err(|_| e))?;
    if native {
        extract_natives(&path, natives)
    } else {
        classpath.push(path);
        Ok(())
    }
}

fn version_meta(roots: &[PathBuf]) -> Res<Value> {
    for root in roots {
        let p = root.join("versions").join("1.8.9").join("1.8.9.json");
        if let Ok(v) = read_json(&p) {
            if v["downloads"]["client"]["url"].is_string() && v["assetIndex"]["url"].is_string() {
                return Ok(v);
            }
        }
    }
    let manifest = get_json(MANIFEST)?;
    let entry = manifest["versions"]
        .as_array()
        .and_then(|a| a.iter().find(|v| v["id"] == "1.8.9"))
        .ok_or("1.8.9 assente dal manifest Mojang")?;
    let dest = roots[roots.len() - 1].join("versions").join("1.8.9").join("1.8.9.json");
    download(entry["url"].as_str().ok_or("Manifest non valido")?, &dest, entry["sha1"].as_str())?;
    read_json(&dest)
}

fn assets(meta: &Value, mc: &Path, onyx: &Path, status: Status) -> Res<PathBuf> {
    let index = &meta["assetIndex"];
    let id = index["id"].as_str().ok_or("assetIndex mancante")?;
    let url = index["url"].as_str().ok_or("assetIndex mancante")?;
    let index_roots = [mc.join("assets"), onyx.join("assets")];
    let index_path = fetch(&index_roots, &format!("indexes/{id}.json"), url, index["sha1"].as_str(), None)?;
    let index_json = match read_json(&index_path) {
        Ok(v) => v,
        Err(e) => {
            log("assets", &e);
            let fresh = index_roots[1].join("indexes").join(format!("{id}.json"));
            download(url, &fresh, index["sha1"].as_str())?;
            read_json(&fresh)?
        }
    };
    let objects = index_json["objects"].as_object().ok_or("Indice assets non valido")?;
    let list: Vec<(&str, u64)> = objects
        .values()
        .filter_map(|o| Some((o["hash"].as_str()?, o["size"].as_u64()?)))
        .filter(|(h, _)| h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .collect();

    let complete = |root: &Path| {
        list.iter().all(|(h, s)| {
            fs::metadata(root.join("objects").join(&h[..2]).join(h)).is_ok_and(|m| m.len() == *s)
        })
    };
    if index_path.starts_with(&index_roots[0]) && complete(&index_roots[0]) {
        return Ok(index_roots[0].clone());
    }

    let target = &index_roots[1];
    let dest_index = target.join("indexes").join(format!("{id}.json"));
    if index_path != dest_index {
        mkdir(&target.join("indexes"))?;
        fs::copy(&index_path, &dest_index).map_err(|e| err("Copia fallita", &dest_index, e))?;
    }
    let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
    thread::scope(|scope| {
        let workers: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| -> Res<()> {
                    while let Some((hash, size)) = list.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let rel = format!("{}/{hash}", &hash[..2]);
                        let out = join(&target.join("objects"), &rel)?;
                        if !fs::metadata(&out).is_ok_and(|m| m.len() == *size) {
                            let official = join(&index_roots[0].join("objects"), &rel)?;
                            mkdir(&target.join("objects").join(&hash[..2]))?;
                            if !fs::metadata(&official).is_ok_and(|m| m.len() == *size)
                                || fs::copy(&official, &out).is_err()
                            {
                                if let Err(e) = download(&format!("{RESOURCES}/{rel}"), &out, Some(hash)) {
                                    warn("assets", &e);
                                }
                            }
                        }
                        let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                        if n % 25 == 0 || n == list.len() {
                            status(&format!("Assets {n}/{}", list.len()));
                        }
                    }
                    Ok(())
                })
            })
            .collect();
        workers
            .into_iter()
            .try_for_each(|w| w.join().map_err(|_| "Download assets interrotto".to_string())?)
    })?;
    Ok(target.clone())
}

/// Auto: profilo moderno se il preset è da installare o se ci sono mod attive in `mods`.
pub fn is_modern(mode: &str, onyx: &Path) -> bool {
    match mode {
        "8" => false,
        "25" => true,
        _ => {
            !onyx.join("preset.done").exists()
                || fs::read_dir(onyx.join("mods"))
                    .is_ok_and(|d| d.flatten().any(|e| e.path().extension().is_some_and(|x| x == "jar")))
        }
    }
}

fn cached(path: &Path, url: &str, valid: impl Fn(&Value) -> bool) -> Res<Value> {
    if let Ok(v) = read_json(path) {
        if valid(&v) {
            return Ok(v);
        }
    }
    let v = get_json(url)?;
    if !valid(&v) {
        return Err(format!("Profilo non valido: {url}"));
    }
    if let Some(dir) = path.parent() {
        mkdir(dir)?;
    }
    fs::write(path, v.to_string()).map_err(|e| err("Impossibile scrivere", path, e))?;
    Ok(v)
}

/// Profilo Ornithe + aggiornamenti librerie (LWJGL, log4j).
fn ornithe_profile(onyx: &Path) -> Res<(Value, Value)> {
    let dir = onyx.join("versions").join("ornithe-1.8.9");
    let profile = cached(
        &dir.join("profile.json"),
        &format!("{ORNITHE}/fabric-loader/1.8.9/{ORNITHE_LOADER}/profile/json"),
        |v| v["mainClass"].is_string() && v["libraries"].is_array(),
    )?;
    let upgrades = cached(&dir.join("libraries.json"), &format!("{ORNITHE}/libraries/1.8.9"), Value::is_array)?;
    Ok((profile, serde_json::json!({ "libraries": upgrades })))
}

fn fabric_profile(onyx: &Path) -> Res<Value> {
    let path = onyx.join("versions").join("legacy-fabric-1.8.9").join("profile.json");
    if let Ok(v) = read_json(&path) {
        return Ok(v);
    }
    let list = get_json(FABRIC)?;
    let list = list.as_array().ok_or("Risposta Legacy Fabric non valida")?;
    let loader = list
        .iter()
        .find(|v| v["loader"]["stable"] == true)
        .or_else(|| list.first())
        .and_then(|v| v["loader"]["version"].as_str())
        .ok_or("Nessun loader Legacy Fabric per 1.8.9")?;
    let profile = get_json(&format!("{FABRIC}/{loader}/profile/json"))?;
    if !profile["mainClass"].is_string() || !profile["libraries"].is_array() {
        return Err("Profilo Legacy Fabric non valido".into());
    }
    mkdir(&onyx.join("versions").join("legacy-fabric-1.8.9"))?;
    fs::write(&path, profile.to_string()).map_err(|e| err("Impossibile scrivere", &path, e))?;
    Ok(profile)
}

/// Scarica un progetto Modrinth e le dipendenze richieste. Ok anche se non esiste.
fn modrinth(project: &str, loaders: &str, mods: &Path, seen: &mut HashSet<String>) -> Res<()> {
    if !project.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') || !seen.insert(project.into()) {
        return Ok(());
    }
    let url = format!(
        "https://api.modrinth.com/v2/project/{project}/version?loaders={}&game_versions=%5B%221.8.9%22%5D",
        loaders.replace('[', "%5B").replace(']', "%5D").replace('"', "%22")
    );
    let versions: Value = match get_json(&url) {
        Ok(v) => v,
        Err(e) if e.ends_with("HTTP 404") => return Ok(()),
        Err(e) => return Err(e),
    };
    let Some(version) = versions.as_array().and_then(|v| v.first()) else { return Ok(()) };
    let files = version["files"].as_array().ok_or("Risposta Modrinth non valida")?;
    let Some(file) = files.iter().find(|f| f["primary"] == true).or_else(|| files.first()) else { return Ok(()) };
    if let (Some(name), Some(url)) = (file["filename"].as_str(), file["url"].as_str()) {
        let dest = join(mods, name)?;
        if name.ends_with(".jar") && !dest.exists() && !mods.join(format!("{name}.disabled")).exists() {
            download(url, &dest, file["hashes"]["sha1"].as_str())?;
        }
    }
    for dep in version["dependencies"].as_array().into_iter().flatten() {
        if dep["dependency_type"] == "required" {
            if let Some(id) = dep["project_id"].as_str() {
                modrinth(id, loaders, mods, seen)?;
            }
        }
    }
    Ok(())
}

/// Preset Ornithe: ogni errore viene saltato e ritentato al prossimo avvio.
fn preset_mods(onyx: &Path, status: Status) {
    let marker = onyx.join("preset.done");
    let mut done: HashSet<String> =
        fs::read_to_string(&marker).unwrap_or_default().lines().map(String::from).collect();
    let mods = onyx.join("mods");
    let mut seen: HashSet<String> = preset::PRESET.iter().map(|m| m.id.to_string()).collect();
    seen.extend(preset::EXCLUDED.map(String::from));
    for (i, m) in preset::PRESET.iter().enumerate() {
        let broken = join(&mods, m.file).is_ok_and(|p| p.exists() && !intact(&p));
        if done.contains(m.id) && !broken {
            continue;
        }
        status(&format!("Preset mod {}/{}: {}", i + 1, preset::PRESET.len(), m.file));
        let Ok(dest) = join(&mods, m.file) else { continue };
        if dest.exists() && !intact(&dest) {
            let _ = fs::remove_file(&dest);
        }
        let present = dest.exists() || mods.join(format!("{}.disabled", m.file)).exists();
        if !present {
            if let Err(e) = download(m.url, &dest, Some(m.hash)) {
                warn("preset", &e);
                continue;
            }
        }
        let mut ok = true;
        if !m.version.is_empty() {
            match get_json(&format!("https://api.modrinth.com/v2/version/{}", m.version)) {
                Ok(v) => {
                    for dep in v["dependencies"].as_array().into_iter().flatten() {
                        if let (true, Some(id)) = (dep["dependency_type"] == "required", dep["project_id"].as_str()) {
                            if let Err(e) = modrinth(id, r#"["ornithe"]"#, &mods, &mut seen) {
                                warn("preset", &format!("dipendenza {id}: {e}"));
                                ok = false;
                            }
                        }
                    }
                }
                Err(e) => {
                    warn("preset", &e);
                    ok = false;
                }
            }
        }
        if ok {
            done.insert(m.id.into());
        }
    }
    if !done.contains("modmenu-ornithe") {
        status("Preset mod: Mod Menu");
        match modrinth("modmenu-ornithe", r#"["ornithe"]"#, &mods, &mut seen) {
            Ok(()) => {
                let installed = fs::read_dir(&mods).is_ok_and(|d| {
                    d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("modmenu"))
                });
                if installed {
                    done.insert("modmenu-ornithe".into());
                } else {
                    warn("preset", "Mod Menu non trovata su Modrinth");
                }
            }
            Err(e) => warn("preset", &format!("Mod Menu: {e}")),
        }
    }
    let _ = fs::write(marker, done.into_iter().collect::<Vec<_>>().join("\n"));
}

fn default_mods(onyx: &Path, status: Status) {
    let marker = onyx.join("defaults.done");
    if marker.exists() {
        return;
    }
    status("Scarico le mod di base…");
    let mods = onyx.join("mods-legacy");
    let mut seen = HashSet::new();
    let mut ok = true;
    for slug in DEFAULT_MODS {
        if let Err(e) = modrinth(slug, r#"["legacy-fabric","fabric"]"#, &mods, &mut seen) {
            warn("mod", &format!("{slug}: {e}"));
            ok = false;
        }
    }
    // In caso di errori di rete si riprova al prossimo avvio.
    if ok {
        let _ = fs::write(marker, "");
    }
}

pub fn prepare(mc: &Path, onyx: &Path, profile: &str, status: Status) -> Res<Game> {
    let roots = [mc.to_path_buf(), onyx.to_path_buf()];
    let natives = onyx.join("natives").join("1.8.9");
    let _ = fs::remove_dir_all(&natives);
    mkdir(&natives)?;

    status("Cerco Minecraft 1.8.9…");
    let meta = version_meta(&roots)?;
    let client = &meta["downloads"]["client"];
    let version_roots = [mc.join("versions"), onyx.join("versions")];
    let jar = fetch(
        &version_roots,
        "1.8.9/1.8.9.jar",
        client["url"].as_str().ok_or("URL client mancante")?,
        client["sha1"].as_str(),
        client["size"].as_u64(),
    )?;

    status(&format!("Configuro il profilo {profile}…"));
    let modern = profile == "ornithe";
    let empty = serde_json::json!({ "libraries": [] });
    let loaded = match profile {
        "ornithe" => ornithe_profile(onyx),
        "legacy" => fabric_profile(onyx).map(|p| (p, empty.clone())),
        _ => Ok((serde_json::json!({ "mainClass": meta["mainClass"], "libraries": [] }), empty.clone())),
    };
    let (fabric, upgrades) = loaded.unwrap_or_else(|e| {
        warn("loader", &format!("non disponibile, avvio senza mod: {e}"));
        (serde_json::json!({ "mainClass": meta["mainClass"], "libraries": [] }), empty)
    });
    status("Controllo librerie…");
    let mut seen = HashSet::new();
    let mut classpath = Vec::new();
    for profile in [&fabric, &upgrades, &meta] {
        for lib in profile["libraries"].as_array().ok_or("Profilo senza librerie")? {
            library(lib, &roots, &mut seen, &mut classpath, &natives)?;
        }
    }
    classpath.push(jar);

    let assets = assets(&meta, mc, onyx, status)?;
    if modern {
        preset_mods(onyx, status);
        deps::check(&onyx.join("mods"), &onyx.join("autodisabled.txt"));
    } else if profile == "legacy" {
        default_mods(onyx, status);
        deps::check(&onyx.join("mods-legacy"), &onyx.join("autodisabled-legacy.txt"));
    }

    let strings = |v: &Value| -> Vec<String> {
        v.as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect()
    };
    let mut jvm_args = strings(&fabric["arguments"]["jvm"]);
    // Configurazione log4j ufficiale Mojang (corregge Log4Shell su 1.8.9).
    let logging = if fabric["logging"]["client"].is_object() {
        &fabric["logging"]["client"]
    } else {
        &meta["logging"]["client"]
    };
    let (Some(arg), Some(id), Some(url)) =
        (logging["argument"].as_str(), logging["file"]["id"].as_str(), logging["file"]["url"].as_str())
    else {
        return Err("Configurazione log mancante in 1.8.9.json".into());
    };
    let config = fetch(
        &[mc.join("assets").join("log_configs"), onyx.join("assets").join("log_configs")],
        id,
        url,
        logging["file"]["sha1"].as_str(),
        logging["file"]["size"].as_u64(),
    )?;
    jvm_args.push(arg.replace("${path}", &config.to_string_lossy()));

    Ok(Game {
        classpath,
        natives,
        assets,
        main_class: fabric["mainClass"].as_str().ok_or("mainClass mancante")?.into(),
        jvm_args,
        game_args: strings(&fabric["arguments"]["game"]),
    })
}
