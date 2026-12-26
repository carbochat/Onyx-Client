//! Segnala le dipendenze mancanti. Non disattiva mai mod: fa fede lo stato su disco.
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

/// Jar con dipendenze mancanti (anche a catena). Non tocca la cartella `mods`.
pub fn check(mods: &Path, record: &Path) -> Vec<String> {
    // Le versioni fino alla 0.5 disattivavano le mod da sole: le ripristina una volta.
    for name in fs::read_to_string(record).unwrap_or_default().lines() {
        let off = mods.join(format!("{name}.disabled"));
        if off.exists() && !mods.join(name).exists() {
            let _ = fs::rename(off, mods.join(name));
        }
    }
    let _ = fs::remove_file(record);
    let mut jars: Vec<(String, HashSet<String>, Vec<String>)> = fs::read_dir(mods)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "jar"))
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let mut ids = HashSet::new();
            let needs = read(fs::File::open(e.path()).ok()?, &mut ids, 0);
            if needs.is_none() {
                warn("mod", &format!("{name}: nessun fabric.mod.json, il loader non la caricherà"));
            }
            Some((name, ids, needs?))
        })
        .collect();
    let mut broken = Vec::new();
    loop {
        let found = jars.iter().enumerate().find_map(|(i, (_, _, needs))| {
            let missing = needs.iter().find(|n| !BUILTIN.contains(&n.as_str()) && !jars.iter().any(|j| j.1.contains(*n)))?;
            Some((i, missing.clone()))
        });
        let Some((i, missing)) = found else { return broken };
        let (name, ..) = jars.remove(i);
        warn("mod", &format!("{name}: dipendenza mancante {missing}, esclusa solo da questo avvio"));
        broken.push(name);
    }
}

/// Copia temporanea delle mod attive senza quelle escluse.
pub fn stage(mods: &Path, staging: &Path, skip: &[String]) -> Res<()> {
    let _ = fs::remove_dir_all(staging);
    mkdir(staging)?;
    for entry in fs::read_dir(mods).map_err(|e| err("Impossibile leggere", mods, e))?.flatten() {
        let name = entry.file_name();
        let excluded = name.to_str().is_some_and(|n| skip.iter().any(|s| s == n));
        if entry.path().extension().is_some_and(|x| x == "jar") && !excluded {
            let to = staging.join(&name);
            if let Err(e) = fs::hard_link(entry.path(), &to).or_else(|_| fs::copy(entry.path(), &to).map(|_| ())) {
                warn("mod", &err("Impossibile preparare", &to, e));
            }
        }
    }
    Ok(())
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

    #[test]
    fn skips_broken_without_renaming() {
        use std::io::Write;
        let dir = std::env::temp_dir().join("onyx-deps-skip");
        let _ = std::fs::remove_dir_all(&dir);
        let (mods, staging) = (dir.join("mods"), dir.join("run"));
        std::fs::create_dir_all(&mods).unwrap();
        for (name, json) in [("a.jar", r#"{"id":"a","depends":{"x":"*"}}"#), ("b.jar", r#"{"id":"b","depends":{"a":"*"}}"#), ("c.jar", r#"{"id":"c"}"#)] {
            let mut z = zip::ZipWriter::new(std::fs::File::create(mods.join(name)).unwrap());
            z.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(json.as_bytes()).unwrap();
            z.finish().unwrap();
        }
        let skip = super::check(&mods, &dir.join("record.txt"));
        assert_eq!(skip.len(), 2);
        super::stage(&mods, &staging, &skip).unwrap();
        assert!(staging.join("c.jar").exists() && !staging.join("a.jar").exists());
        assert!(mods.join("a.jar").exists() && mods.join("b.jar").exists());
    }
}
