use serde_json::Value;
use sha1::{Digest, Sha1};
use sha2::{Sha256, Sha512};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Duration,
};

pub type Res<T> = Result<T, String>;

pub fn err(ctx: &str, path: &Path, e: impl std::fmt::Display) -> String {
    format!("{ctx} {}: {e}", path.display())
}

pub fn data_dir() -> Res<PathBuf> {
    dirs::data_dir().ok_or_else(|| "Cartella dati utente non trovata".into())
}

pub fn onyx_dir() -> Res<PathBuf> {
    Ok(data_dir()?.join(".onyx"))
}

/// Unisce un percorso relativo "a/b/c" componente per componente, senza risalite.
pub fn join(root: &Path, rel: &str) -> Res<PathBuf> {
    let mut p = root.to_path_buf();
    for part in rel.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.contains(['\\', ':']) {
            return Err(format!("Percorso non valido: {rel}"));
        }
        p.push(part);
    }
    Ok(p)
}

pub fn mkdir(p: &Path) -> Res<()> {
    fs::create_dir_all(p).map_err(|e| err("Impossibile creare", p, e))
}

pub fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(60))
            .user_agent("OnyxClient/0.2 (com.onyx.client)")
            .build()
    })
}

pub fn get_json(url: &str) -> Res<Value> {
    agent()
        .get(url)
        .call()
        .map_err(|e| format!("Rete: {e}"))?
        .into_json()
        .map_err(|e| format!("Risposta non valida da {url}: {e}"))
}

pub fn read_json(p: &Path) -> Res<Value> {
    let s = fs::read_to_string(p).map_err(|e| err("Impossibile leggere", p, e))?;
    serde_json::from_str(&s).map_err(|e| err("JSON non valido", p, e))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Scarica su file temporaneo, verifica l'hash (SHA-1/256/512 in base alla lunghezza) e rinomina.
pub fn download(url: &str, dest: &Path, hash: Option<&str>) -> Res<()> {
    if let Some(dir) = dest.parent() {
        mkdir(dir)?;
    }
    let mut part = dest.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let mut last = String::new();
    for _ in 0..3 {
        let result = (|| -> Res<()> {
            let mut reader = agent().get(url).call().map_err(|e| e.to_string())?.into_reader();
            let mut file = fs::File::create(&part).map_err(|e| e.to_string())?;
            let (mut h1, mut h256, mut h512) = (Sha1::new(), Sha256::new(), Sha512::new());
            let mut buf = [0u8; 64 * 1024];
            loop {
                let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                match hash.map(str::len) {
                    Some(64) => h256.update(&buf[..n]),
                    Some(128) => h512.update(&buf[..n]),
                    _ => h1.update(&buf[..n]),
                }
                file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            }
            let got = match hash.map(str::len) {
                Some(64) => hex(&h256.finalize()),
                Some(128) => hex(&h512.finalize()),
                _ => hex(&h1.finalize()),
            };
            if hash.is_some_and(|s| !s.eq_ignore_ascii_case(&got)) {
                return Err("checksum errato".into());
            }
            drop(file);
            fs::rename(&part, dest).map_err(|e| e.to_string())
        })();
        match result {
            Ok(()) => return Ok(()),
            Err(e) => last = e,
        }
    }
    let _ = fs::remove_file(&part);
    Err(format!("Download fallito {url}: {last}"))
}

/// Cerca `rel` nelle radici (in ordine); se manca lo scarica nell'ultima.
pub fn fetch(roots: &[PathBuf], rel: &str, url: &str, sha1: Option<&str>, size: Option<u64>) -> Res<PathBuf> {
    for root in roots {
        let p = join(root, rel)?;
        if fs::metadata(&p).is_ok_and(|m| m.is_file() && size.map_or(true, |s| m.len() == s)) {
            return Ok(p);
        }
    }
    let dest = join(roots.last().ok_or("Nessuna cartella")?, rel)?;
    download(url, &dest, sha1)?;
    Ok(dest)
}
