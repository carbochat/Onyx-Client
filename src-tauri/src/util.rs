use serde_json::Value;
use sha1::{Digest, Sha1};
use sha2::{Sha256, Sha512};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{atomic::{AtomicUsize, Ordering}, Mutex, OnceLock},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub type Res<T> = Result<T, String>;

pub static WARNINGS: AtomicUsize = AtomicUsize::new(0);

/// Data e ora UTC (algoritmo civil-from-days).
fn timestamp(secs: u64) -> String {
    let z = (secs / 86400) as i64 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + i64::from(m <= 2);
    let t = secs % 86400;
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}Z", t / 3600, t / 60 % 60, t % 60)
}

/// Scrive in .onyx/launcher.log. Non passare mai token nei messaggi.
pub fn log(module: &str, message: &str) {
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Ok(dir) = onyx_dir() else { return };
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("launcher.log");
    if fs::metadata(&path).is_ok_and(|m| m.len() > 2_000_000) {
        let _ = fs::rename(&path, dir.join("launcher.old.log"));
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{} [{module}] {message}", timestamp(now));
    }
}

pub fn error(module: &str, message: &str) {
    log(module, &format!("ERRORE: {message}"));
}

pub fn warn(module: &str, message: &str) {
    WARNINGS.fetch_add(1, Ordering::Relaxed);
    log(module, &format!("AVVISO: {message}"));
}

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

/// Ritenta un'operazione su file bloccati (antivirus, indicizzazione).
pub fn unlock<T>(mut op: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    for i in 1..6 {
        match op() {
            Ok(v) => return Ok(v),
            Err(_) => thread::sleep(Duration::from_millis(300 * i)),
        }
    }
    op()
}

pub fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(60))
            .user_agent("OnyxClient/0.4 (com.onyx.client)")
            .build()
    })
}

/// GET con retry e backoff. 404 e altri 4xx (tranne 408/429) non vengono ritentati.
pub fn get(url: &str, accept: &str) -> Res<ureq::Response> {
    let mut last = String::new();
    for attempt in 0..3 {
        match agent().get(url).set("Accept", accept).call() {
            Ok(r) => return Ok(r),
            Err(ureq::Error::Status(code, _)) => {
                last = format!("HTTP {code}");
                log("rete", &format!("AVVISO: {url} -> {last}"));
                if code < 500 && code != 408 && code != 429 {
                    break;
                }
            }
            Err(e) => {
                last = e.to_string();
                log("rete", &format!("AVVISO: {url} -> {last}"));
            }
        }
        if attempt < 2 {
            thread::sleep(Duration::from_secs(1 << attempt));
        }
    }
    Err(format!("{url}: {last}"))
}

pub fn get_json(url: &str) -> Res<Value> {
    get(url, "application/json")?.into_json().map_err(|e| {
        log("rete", &format!("{url} -> JSON non valido: {e}"));
        format!("Risposta non valida da {url}")
    })
}

pub fn read_json(p: &Path) -> Res<Value> {
    let s = fs::read_to_string(p).map_err(|e| err("Impossibile leggere", p, e))?;
    serde_json::from_str(&s).map_err(|e| err("JSON non valido", p, e))
}

/// File non vuoto e, per jar/zip, con indice leggibile.
pub fn intact(p: &Path) -> bool {
    if !fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() > 0) {
        return false;
    }
    if p.extension().is_some_and(|e| e == "jar" || e == "zip") {
        return fs::File::open(p).is_ok_and(|f| zip::ZipArchive::new(f).is_ok());
    }
    true
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Scarica su file temporaneo, verifica lunghezza e hash (SHA-1/256/512) e rinomina.
pub fn download(url: &str, dest: &Path, hash: Option<&str>) -> Res<()> {
    download_with(url, dest, hash, &mut |_, _| {})
}

pub fn download_with(url: &str, dest: &Path, hash: Option<&str>, progress: &mut dyn FnMut(u64, Option<u64>)) -> Res<()> {
    if let Some(dir) = dest.parent() {
        mkdir(dir)?;
    }
    let mut part = dest.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let mut last = String::new();
    for attempt in 0..3 {
        // Gli errori HTTP sono già ritentati da `get`.
        let response = get(url, "*/*")?;
        let result = (|| -> Res<()> {
            let expected: Option<u64> = response.header("Content-Length").and_then(|v| v.parse().ok());
            let mut reader = response.into_reader();
            let mut file = unlock(|| fs::File::create(&part)).map_err(|e| e.to_string())?;
            let (mut h1, mut h256, mut h512) = (Sha1::new(), Sha256::new(), Sha512::new());
            let mut buf = [0u8; 64 * 1024];
            let mut total = 0u64;
            loop {
                let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                total += n as u64;
                progress(total, expected);
                match hash.map(str::len) {
                    Some(64) => h256.update(&buf[..n]),
                    Some(128) => h512.update(&buf[..n]),
                    _ => h1.update(&buf[..n]),
                }
                file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            }
            if total == 0 || expected.is_some_and(|e| e != total) {
                return Err(format!("file incompleto ({total} byte)"));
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
            unlock(|| fs::rename(&part, dest)).map_err(|e| e.to_string())
        })();
        match result {
            Ok(()) => return Ok(()),
            Err(e) => {
                log("download", &format!("AVVISO: {url} -> {e} (tentativo {})", attempt + 1));
                let _ = fs::remove_file(&part);
                last = e;
                thread::sleep(Duration::from_secs(1 << attempt));
            }
        }
    }
    Err(format!("Download fallito {url}: {last}"))
}

/// Cerca `rel` nelle radici (in ordine); se manca o è corrotto lo scarica nell'ultima.
pub fn fetch(roots: &[PathBuf], rel: &str, url: &str, hash: Option<&str>, size: Option<u64>) -> Res<PathBuf> {
    for root in roots {
        let p = join(root, rel)?;
        if size.map_or(true, |s| fs::metadata(&p).is_ok_and(|m| m.len() == s)) && intact(&p) {
            return Ok(p);
        }
    }
    let dest = join(roots.last().ok_or("Nessuna cartella")?, rel)?;
    download(url, &dest, hash)?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    #[test]
    fn date() {
        assert_eq!(super::timestamp(1_798_156_800), "2026-12-25 00:00:00Z");
    }
}
