//! Disattiva le mod con dipendenze mancanti, che bloccherebbero l'avvio del loader.
use crate::util::*;
use serde_json::Value;
use std::{
    collections::HashSet,
    fs,
    io::{Cursor, Read, Seek},
    path::{Path, PathBuf},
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

pub fn check(mods: &Path, record: &Path) {
    // Riattiva quelle disattivate in precedenza: la dipendenza può essere arrivata.
    for name in fs::read_to_string(record).unwrap_or_default().lines() {
        let off = mods.join(format!("{name}.disabled"));
        if off.exists() && !mods.join(name).exists() {
            let _ = fs::rename(off, mods.join(name));
        }
    }
    let mut disabled = Vec::new();
    loop {
        let mut ids = HashSet::new();
        let jars: Vec<(PathBuf, Vec<String>)> = fs::read_dir(mods)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "jar"))
            .filter_map(|p| {
                let needs = read(fs::File::open(&p).ok()?, &mut ids, 0)?;
                Some((p, needs))
            })
            .collect();
        let broken = jars.iter().find_map(|(path, needs)| {
            let missing = needs.iter().find(|n| !ids.contains(*n) && !BUILTIN.contains(&n.as_str()))?;
            Some((path, missing))
        });
        let Some((path, missing)) = broken else { break };
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { break };
        warn("mod", &format!("{name} disattivata: manca la dipendenza {missing}"));
        let off = mods.join(format!("{name}.disabled"));
        let _ = fs::remove_file(&off);
        if unlock(|| fs::rename(path, &off)).is_err() {
            break;
        }
        disabled.push(name.to_string());
    }
    let _ = fs::write(record, disabled.join("\n"));
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    #[test]
    fn disables_and_restores() {
        let dir = std::env::temp_dir().join("onyx-deps-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let make = |name: &str, json: &str| {
            let mut z = zip::ZipWriter::new(std::fs::File::create(dir.join(name)).unwrap());
            z.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(json.as_bytes()).unwrap();
            z.finish().unwrap();
        };
        make("a.jar", r#"{"id":"a","depends":{"b":"*","minecraft":"*"}}"#);
        let record = dir.join("record.txt");
        super::check(&dir, &record);
        assert!(dir.join("a.jar.disabled").exists());
        make("b.jar", r#"{"id":"b"}"#);
        super::check(&dir, &record);
        assert!(dir.join("a.jar").exists());
    }
}
