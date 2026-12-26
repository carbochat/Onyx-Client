//! Segnala le dipendenze mancanti. Non disattiva mai mod: fa fede lo stato su disco.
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
    // Le versioni fino alla 0.5 disattivavano le mod da sole: le ripristina una volta.
    for name in fs::read_to_string(record).unwrap_or_default().lines() {
        let off = mods.join(format!("{name}.disabled"));
        if off.exists() && !mods.join(name).exists() {
            let _ = fs::rename(off, mods.join(name));
        }
    }
    let _ = fs::remove_file(record);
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
    for (path, needs) in &jars {
        for missing in needs.iter().filter(|n| !ids.contains(*n) && !BUILTIN.contains(&n.as_str())) {
            warn("mod", &format!("{}: dipendenza non trovata: {missing}", path.display()));
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn restores_auto_disabled() {
        let dir = std::env::temp_dir().join("onyx-deps-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a+1.jar.disabled"), "x").unwrap();
        let record = dir.join("record.txt");
        std::fs::write(&record, "a+1.jar").unwrap();
        super::check(&dir, &record);
        assert!(dir.join("a+1.jar").exists() && !record.exists());
    }
}
