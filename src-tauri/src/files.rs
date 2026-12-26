use crate::util::*;
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, serde::Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Mods,
    Legacy,
    Packs,
}

impl Kind {
    pub fn ext(self) -> &'static str {
        match self {
            Kind::Mods | Kind::Legacy => "jar",
            Kind::Packs => "zip",
        }
    }
    fn dir(self) -> Res<PathBuf> {
        let d = onyx_dir()?.join(match self {
            Kind::Mods => "mods",
            Kind::Legacy => "mods-legacy",
            Kind::Packs => "resourcepacks",
        });
        mkdir(&d)?;
        Ok(d)
    }
}

#[derive(Serialize)]
pub struct Entry {
    pub name: String,
    pub enabled: bool,
}

fn options() -> Res<PathBuf> {
    Ok(onyx_dir()?.join("options.txt"))
}

/// Resource pack attivi secondo options.txt.
fn active_packs() -> Res<Vec<String>> {
    let text = fs::read_to_string(options()?).unwrap_or_default();
    Ok(text
        .lines()
        .find_map(|l| l.strip_prefix("resourcePacks:"))
        .and_then(|v| serde_json::from_str(v).ok())
        .unwrap_or_default())
}

fn set_pack(name: &str, on: bool) -> Res<()> {
    let mut packs = active_packs()?;
    packs.retain(|p| p != name);
    if on {
        packs.push(name.into());
    }
    let path = options()?;
    let text = fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> = text.lines().filter(|l| !l.starts_with("resourcePacks:")).map(String::from).collect();
    lines.push(format!("resourcePacks:{}", serde_json::to_string(&packs).map_err(|e| e.to_string())?));
    fs::write(&path, lines.join("\n") + "\n").map_err(|e| err("Impossibile scrivere", &path, e))
}

fn file(kind: Kind, name: &str) -> Res<PathBuf> {
    if name.contains('/') {
        return Err("Nome file non valido".into());
    }
    join(&kind.dir()?, name)
}

/// Migrazione (prima) e creazione delle cartelle di lavoro.
pub fn setup() -> Res<()> {
    let onyx = onyx_dir()?;
    mkdir(&onyx)?;
    migrate()?;
    for dir in ["mods", "mods-legacy", "resourcepacks", "logs", "runtimes"] {
        mkdir(&onyx.join(dir))?;
    }
    Ok(())
}

/// Le mod installate dalla 0.2 erano per Legacy Fabric: le sposta in `mods-legacy`.
fn migrate() -> Res<()> {
    let onyx = onyx_dir()?;
    let (mods, legacy) = (onyx.join("mods"), onyx.join("mods-legacy"));
    if legacy.exists() {
        return Ok(());
    }
    mkdir(&legacy)?;
    for entry in fs::read_dir(&mods).into_iter().flatten().flatten() {
        if entry.path().is_file() {
            if let Err(e) = unlock(|| fs::rename(entry.path(), legacy.join(entry.file_name()))) {
                warn("file", &err("Impossibile spostare", &entry.path(), e));
            }
        }
    }
    Ok(())
}

pub fn list(kind: Kind) -> Res<Vec<Entry>> {
    let dir = kind.dir()?;
    let active = active_packs()?;
    let suffix = format!(".{}", kind.ext());
    let mut out: Vec<Entry> = fs::read_dir(&dir)
        .map_err(|e| err("Impossibile leggere", &dir, e))?
        .flatten()
        .filter(|e| e.path().is_file())
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let lower = name.to_lowercase();
            let enabled = match kind {
                Kind::Mods | Kind::Legacy if lower.ends_with(&suffix) => true,
                Kind::Mods | Kind::Legacy if lower.ends_with(".jar.disabled") => false,
                Kind::Packs if lower.ends_with(&suffix) => active.contains(&name),
                _ => return None,
            };
            Some(Entry { name, enabled })
        })
        .collect();
    out.sort_by_key(|e| e.name.to_lowercase());
    Ok(out)
}

pub fn add(kind: Kind, paths: &[PathBuf]) -> Res<usize> {
    let mut count = 0;
    for src in paths {
        let ok = src.is_file() && src.extension().is_some_and(|e| e.eq_ignore_ascii_case(kind.ext()));
        let Some(name) = src.file_name().and_then(|n| n.to_str()).filter(|_| ok) else { continue };
        let dest = file(kind, name)?;
        let same = fs::canonicalize(src).ok().is_some_and(|s| fs::canonicalize(&dest).ok() == Some(s));
        if !same {
            fs::copy(src, &dest).map_err(|e| err("Copia fallita", Path::new(name), e))?;
        }
        match kind {
            Kind::Mods | Kind::Legacy => {
                let _ = fs::remove_file(file(kind, &format!("{name}.disabled"))?);
            }
            Kind::Packs => set_pack(name, true)?,
        }
        count += 1;
    }
    if count == 0 && !paths.is_empty() {
        return Err(format!("Sono accettati solo file .{}", kind.ext()));
    }
    Ok(count)
}

pub fn toggle(kind: Kind, name: &str, enabled: bool) -> Res<()> {
    if kind == Kind::Packs {
        file(kind, name)?;
        return set_pack(name, enabled);
    }
    let base = name.strip_suffix(".disabled").unwrap_or(name);
    let (on, off) = (file(kind, base)?, file(kind, &format!("{base}.disabled"))?);
    let (from, to) = if enabled { (off, on) } else { (on, off) };
    // Già nello stato richiesto.
    if !from.exists() && to.exists() {
        return Ok(());
    }
    if to.exists() {
        fs::remove_file(&to).map_err(|e| err("Impossibile sostituire", &to, e))?;
    }
    unlock(|| fs::rename(&from, &to)).map_err(|e| err("Impossibile rinominare (gioco aperto?)", &from, e))?;
    log("mod", &format!("{base}: {}", if enabled { "attivata" } else { "disattivata" }));
    Ok(())
}

pub fn delete(kind: Kind, name: &str) -> Res<()> {
    let path = file(kind, name)?;
    fs::remove_file(&path).map_err(|e| err("Impossibile eliminare", &path, e))?;
    if kind == Kind::Packs {
        set_pack(name, false)?;
    }
    Ok(())
}
