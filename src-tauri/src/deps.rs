//! Isolamento delle mod incompatibili: rinomina in `.jar.disabled`, non elimina mai nulla.
use crate::util::*;
use serde_json::Value;
use std::{
    collections::HashSet,
    fs,
    io::{Cursor, Read, Seek},
    path::Path,
};

const BUILTIN: [&str; 6] = ["minecraft", "java", "fabricloader", "fabric-loader", "fabric", "mixinextras"];

/// Raccoglie id forniti (anche dai jar annidati) e restituisce le dipendenze richieste.
fn read<R: Read + Seek>(reader: R, ids: &mut HashSet<String>, depth: u8) -> Option<Vec<String>> {
    let mut zip = zip::ZipArchive::new(reader).ok()?;
    let mut text = String::new();
    zip.by_name("fabric.mod.json").ok()?.read_to_string(&mut text).ok()?;
    let meta: Value = serde_json::from_str(&text).ok()?;
    ids.extend(meta["id"].as_str().map(String::from));
    ids.extend(meta["provides"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)));
    let mut needs: Vec<String> = meta["depends"].as_object().map(|d| d.keys().cloned().collect()).unwrap_or_default();
    for nested in meta["jars"].as_array().into_iter().flatten().filter_map(|j| j["file"].as_str()) {
        let mut bytes = Vec::new();
        let ok = zip.by_name(nested).ok().is_some_and(|mut f| f.read_to_end(&mut bytes).is_ok());
        if ok && depth < 3 {
            needs.extend(read(Cursor::new(bytes), ids, depth + 1).unwrap_or_default());
        }
    }
    Some(needs)
}

struct Jar {
    file: String,
    ids: HashSet<String>,
    needs: Vec<String>,
    java: u32,
    id: String,
}

/// Java richiesto: `depends.java` e versione di classe degli entrypoint.
fn required_java<R: Read + Seek>(zip: &mut zip::ZipArchive<R>, meta: &Value) -> u32 {
    let declared = meta["depends"]["java"]
        .as_str()
        .filter(|s| s.trim_start().starts_with(">="))
        .and_then(|s| s.split(|c: char| !c.is_ascii_digit()).find(|p| !p.is_empty())?.parse().ok())
        .unwrap_or(0);
    let classes = meta["entrypoints"]
        .as_object()
        .into_iter()
        .flat_map(|m| m.values())
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(|e| e.as_str().or_else(|| e["value"].as_str()));
    classes
        .filter_map(|c| {
            let path = format!("{}.class", c.split("::").next()?.replace('.', "/"));
            let mut header = [0u8; 8];
            zip.by_name(&path).ok()?.read_exact(&mut header).ok()?;
            Some(u32::from(u16::from_be_bytes([header[6], header[7]])).saturating_sub(44))
        })
        .fold(declared, u32::max)
}

fn scan(mods: &Path) -> Vec<Jar> {
    fs::read_dir(mods)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "jar"))
        .filter_map(|e| {
            let file = e.file_name().into_string().ok()?;
            let mut ids = HashSet::new();
            let needs = read(fs::File::open(e.path()).ok()?, &mut ids, 0);
            let mut zip = zip::ZipArchive::new(fs::File::open(e.path()).ok()?).ok()?;
            let mut text = String::new();
            if let Ok(mut f) = zip.by_name("fabric.mod.json") {
                let _ = f.read_to_string(&mut text);
            }
            let meta: Value = serde_json::from_str(&text).unwrap_or_default();
            let java = required_java(&mut zip, &meta);
            if needs.is_none() && !file.is_empty() && zip.by_name("mcmod.info").is_err() {
                warn("mod", &format!("{file}: nessun fabric.mod.json valido, il loader la ignora"));
            }
            let id = meta["id"].as_str().unwrap_or_default().to_string();
            Some(Jar { file, ids, needs: needs.unwrap_or_default(), java, id })
        })
        .collect()
}


/// Id richiesti e non presenti tra le mod attive.
pub fn missing(mods: &Path) -> Vec<String> {
    let jars = scan(mods);
    let mut out: Vec<String> = jars
        .iter()
        .flat_map(|j| &j.needs)
        .filter(|n| !BUILTIN.contains(&n.as_str()) && !jars.iter().any(|j| j.ids.contains(*n)))
        .cloned()
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Classi compilate per una Java più recente (campione escluso META-INF).
fn newest_class(path: &Path) -> u32 {
    let Some(mut zip) = fs::File::open(path).ok().and_then(|f| zip::ZipArchive::new(f).ok()) else { return 0 };
    let names: Vec<String> = zip
        .file_names()
        .filter(|n| n.ends_with(".class") && !n.starts_with("META-INF") && !n.ends_with("module-info.class"))
        .take(40)
        .map(String::from)
        .collect();
    names
        .iter()
        .filter_map(|n| {
            let mut header = [0u8; 8];
            zip.by_name(n).ok()?.read_exact(&mut header).ok()?;
            Some(u32::from(u16::from_be_bytes([header[6], header[7]])).saturating_sub(44))
        })
        .max()
        .unwrap_or(0)
}

/// Le mod Ornithe usano i nomi `net/minecraft/unmapped/`, che Legacy Fabric non ha.
fn uses_ornithe_names(path: &Path) -> bool {
    const MARK: &[u8] = b"net/minecraft/unmapped/";
    let Some(mut zip) = fs::File::open(path).ok().and_then(|f| zip::ZipArchive::new(f).ok()) else { return false };
    (0..zip.len()).any(|i| {
        let Ok(mut entry) = zip.by_index(i) else { return false };
        if !entry.name().ends_with(".class") && !entry.name().ends_with("refmap.json") {
            return false;
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).is_ok() && bytes.windows(MARK.len()).any(|w| w == MARK)
    })
}

/// Per le istanze Legacy Fabric e Forge: elenca i jar inadatti senza toccarli.
pub fn incompatible(mods: &Path, java: u32, loader: &str) -> Vec<(String, String)> {
    scan(mods)
        .into_iter()
        .filter_map(|jar| {
            let path = mods.join(&jar.file);
            let has = |name: &str| {
                fs::File::open(&path)
                    .ok()
                    .and_then(|f| zip::ZipArchive::new(f).ok())
                    .is_some_and(|mut z| z.by_name(name).is_ok())
            };
            let newest = jar.java.max(newest_class(&path));
            let ornithe = jar.needs.iter().chain(jar.ids.iter()).any(|n| n.starts_with("osl") || n.starts_with("oneconfig"));
            let reason = if newest > java {
                format!("richiede Java {newest} (in uso Java {java})")
            } else if loader == "forge" && has("fabric.mod.json") && !has("mcmod.info") {
                "altro loader: mod Fabric in un'istanza Forge".into()
            } else if loader == "legacy-fabric" && !has("fabric.mod.json") {
                "altro loader: non è una mod Fabric".into()
            } else if loader == "legacy-fabric" && (ornithe || uses_ornithe_names(&path)) {
                "altro loader: mod Ornithe in un'istanza Legacy Fabric".into()
            } else {
                return None;
            };
            Some((jar.file, reason))
        })
        .collect()
}

/// Mod note che modificano la rete di Minecraft.
pub fn network_mods(mods: &Path) -> Vec<String> {
    scan(mods)
        .into_iter()
        .map(|j| j.file)
        .filter(|f| ["sarcio", "slipstream"].iter().any(|n| f.to_lowercase().contains(n)))
        .collect()
}

fn after<'a>(line: &'a str, marker: &str, end: char) -> Option<&'a str> {
    line.split_once(marker)?.1.split(end).next().filter(|s| !s.is_empty())
}

fn has_class(mods: &Path, file: &str, class: &str) -> bool {
    fs::File::open(mods.join(file))
        .ok()
        .and_then(|f| zip::ZipArchive::new(f).ok())
        .is_some_and(|mut z| z.by_name(&format!("{class}.class")).is_ok())
}

/// Individua dall'output la mod che ha impedito l'avvio.
pub fn culprit(mods: &Path, output: &str) -> Option<(String, String)> {
    let jars = scan(mods);
    for line in output.lines().map(str::trim) {
        let failed = ["rror", "xception", "ail"].iter().any(|w| line.contains(w));
        let id = after(line, "provided by '", '\'')
            .or_else(|| {
                let conflict = ["requires", "incompatible", "breaks"].iter().any(|w| line.contains(w));
                let rest = line.split_once("Mod '").filter(|_| conflict)?.1;
                after(rest, "' (", ')')
            })
            .or_else(|| {
                let token = line.split_once("from mod ").filter(|_| failed)?.1;
                token.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')).next()
            });
        let jar = id.and_then(|id| jars.iter().find(|j| j.ids.contains(id))).or_else(|| {
            let class = after(line, "UnsupportedClassVersionError: ", ' ')?.replace('.', "/");
            jars.iter().find(|j| has_class(mods, &j.file, &class))
        });
        if let Some(jar) = jar {
            return Some((jar.file.clone(), line.chars().take(240).collect()));
        }
    }
    None
}

/// (file, id) delle mod attive con un fabric.mod.json.
pub fn ids(mods: &Path) -> Vec<(String, String)> {
    scan(mods).into_iter().filter(|j| !j.id.is_empty()).map(|j| (j.file, j.id)).collect()
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    #[test]
    fn java8_rejects_without_touching() {
        let dir = std::env::temp_dir().join("onyx-incompatible");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, json) in [("a.jar", r#"{"id":"a","depends":{"java":">=21"}}"#), ("b.jar", r#"{"id":"b"}"#)] {
            let mut z = zip::ZipWriter::new(std::fs::File::create(dir.join(name)).unwrap());
            z.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(json.as_bytes()).unwrap();
            z.finish().unwrap();
        }
        let bad = super::incompatible(&dir, 8, "legacy-fabric");
        assert_eq!((bad.len(), bad[0].0.as_str()), (1, "a.jar"));
        assert!(dir.join("a.jar").exists());
        assert_eq!(super::ids(&dir).len(), 2);
    }
}
