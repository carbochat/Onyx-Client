#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

const OPTIONS: &str = "fancyGraphics:false\nrenderDistance:8\nao:0\nrenderClouds:false\nparticles:2\nenableVsync:false\nmaxFps:260\nuseVbo:true\nfboEnable:true\nmipmapLevels:0\nentityShadows:false\nanaglyph3d:false\n";

type Res<T> = Result<T, String>;

fn err(ctx: &str, path: &Path, e: impl std::fmt::Display) -> String {
    format!("{ctx} {}: {e}", path.display())
}

/// Primo percorso esistente tra .onyx e .minecraft.
fn find(roots: &[PathBuf], rel: &str) -> Res<PathBuf> {
    roots
        .iter()
        .map(|r| r.join(rel))
        .find(|p| p.is_file())
        .ok_or_else(|| format!("File mancante: {}", roots[0].join(rel).display()))
}

fn allowed(lib: &Value) -> bool {
    let Some(rules) = lib["rules"].as_array() else { return true };
    let os = if cfg!(windows) { "windows" } else if cfg!(target_os = "macos") { "osx" } else { "linux" };
    let mut ok = false;
    for r in rules {
        if r["os"]["name"].as_str().map_or(true, |n| n == os) {
            ok = r["action"] == "allow";
        }
    }
    ok
}

/// "gruppo:nome:versione" -> percorso Maven relativo.
fn maven(name: &str, classifier: Option<&str>) -> Option<String> {
    let mut p = name.split(':');
    let (g, a, v) = (p.next()?, p.next()?, p.next()?);
    let c = classifier.map(|c| format!("-{c}")).unwrap_or_default();
    Some(format!("{}/{a}/{v}/{a}-{v}{c}.jar", g.replace('.', "/")))
}

fn extract_natives(jar: &Path, dest: &Path) -> Res<()> {
    let file = fs::File::open(jar).map_err(|e| err("Impossibile aprire", jar, e))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| err("Jar corrotto", jar, e))?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| err("Jar corrotto", jar, e))?;
        let name = entry.name().to_string();
        if name.contains('/') || ![".dll", ".so", ".dylib", ".jnilib"].iter().any(|x| name.ends_with(x)) {
            continue;
        }
        let out = dest.join(&name);
        // Un file in uso da un'istanza già aperta viene riutilizzato.
        match fs::File::create(&out) {
            Ok(mut f) => {
                std::io::copy(&mut entry, &mut f).map_err(|e| err("Scrittura fallita", &out, e))?;
            }
            Err(_) if out.is_file() => {}
            Err(e) => return Err(err("Scrittura fallita", &out, e)),
        }
    }
    Ok(())
}

fn find_java(custom: &str, mc: &Path) -> Res<PathBuf> {
    let custom = custom.trim().trim_matches('"');
    if !custom.is_empty() {
        let mut p = PathBuf::from(custom);
        if p.is_dir() {
            let exe = if cfg!(windows) { "javaw.exe" } else { "java" };
            p = if p.join("bin").is_dir() { p.join("bin").join(exe) } else { p.join(exe) };
        }
        return if p.is_file() { Ok(p) } else { Err(format!("Java non trovato: {}", p.display())) };
    }
    if cfg!(windows) {
        // Runtime Java 8 installato dal launcher ufficiale.
        let rel = "runtime/jre-legacy/windows-x64/jre-legacy/bin/javaw.exe";
        let mut found = vec![mc.join(rel)];
        if let Ok(pf) = env::var("ProgramFiles(x86)") {
            found.push(Path::new(&pf).join("Minecraft Launcher").join(rel));
        }
        if let Some(local) = dirs::data_local_dir() {
            found.push(local.join("Packages/Microsoft.4297127D64EC6_8wekyb3d8bbwe/LocalCache/Local").join(rel));
        }
        if let Some(p) = found.into_iter().find(|p| p.is_file()) {
            return Ok(p);
        }
        return Ok("javaw".into());
    }
    Ok("java".into())
}

fn launch(nickname: String, ram: u32, java_path: String) -> Res<String> {
    let nick = nickname.trim();
    if nick.is_empty() || nick.len() > 16 || !nick.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("Nickname non valido: 1-16 caratteri tra lettere, numeri e _".into());
    }
    let data = dirs::data_dir().ok_or("Cartella dati utente non trovata")?;
    let onyx = data.join(".onyx");
    let mc = data.join(".minecraft");
    let version = onyx.join("versions/1.8.9");
    let natives = onyx.join("natives/1.8.9");
    let logs = onyx.join("logs");
    for d in [&version, &natives, &logs, &onyx.join("libraries"), &onyx.join("assets")] {
        fs::create_dir_all(d).map_err(|e| err("Impossibile creare", d, e))?;
    }
    let options = onyx.join("options.txt");
    if !options.exists() {
        fs::write(&options, OPTIONS).map_err(|e| err("Impossibile scrivere", &options, e))?;
    }

    let jar = version.join("1.8.9.jar");
    if !jar.is_file() {
        return Err(format!("Manca il client. Copia 1.8.9.jar in: {}", jar.display()));
    }
    let roots = [onyx.clone(), mc.clone()];
    let meta_path = find(&roots, "versions/1.8.9/1.8.9.json")?;
    let meta = fs::read_to_string(&meta_path).map_err(|e| err("Impossibile leggere", &meta_path, e))?;
    let meta: Value = serde_json::from_str(&meta).map_err(|e| err("JSON non valido", &meta_path, e))?;

    let arch = if cfg!(target_pointer_width = "64") { "64" } else { "32" };
    let os = if cfg!(windows) { "windows" } else if cfg!(target_os = "macos") { "osx" } else { "linux" };
    let mut classpath = Vec::new();
    for lib in meta["libraries"].as_array().ok_or("1.8.9.json senza librerie")? {
        if !allowed(lib) {
            continue;
        }
        let name = lib["name"].as_str().ok_or("Libreria senza nome in 1.8.9.json")?;
        if let Some(c) = lib["natives"][os].as_str() {
            let rel = maven(name, Some(&c.replace("${arch}", arch))).ok_or("Nome libreria non valido")?;
            extract_natives(&find(&roots, &format!("libraries/{rel}"))?, &natives)?;
        } else {
            let rel = maven(name, None).ok_or("Nome libreria non valido")?;
            classpath.push(find(&roots, &format!("libraries/{rel}"))?);
        }
    }
    classpath.push(jar);
    let classpath = env::join_paths(&classpath).map_err(|e| format!("Classpath non valido: {e}"))?;

    let assets = roots
        .iter()
        .map(|r| r.join("assets"))
        .find(|a| a.join("indexes/1.8.json").is_file())
        .ok_or_else(|| format!("File mancante: {}", onyx.join("assets/indexes/1.8.json").display()))?;

    let java = find_java(&java_path, &mc)?;
    let log_path = logs.join("latest.log");
    let log = fs::File::create(&log_path).map_err(|e| err("Impossibile creare", &log_path, e))?;
    let log_err = log.try_clone().map_err(|e| err("Impossibile aprire", &log_path, e))?;

    let ram = ram.clamp(2, 8);
    let mut cmd = Command::new(&java);
    cmd.args([
        "-Xms1G".to_string(),
        format!("-Xmx{ram}G"),
        "-XX:+UseG1GC".into(),
        "-XX:MaxGCPauseMillis=32".into(),
        "-XX:+ParallelRefProcEnabled".into(),
        "-XX:+DisableExplicitGC".into(),
    ])
    .arg(format!("-Djava.library.path={}", natives.display()))
    .arg("-cp")
    .arg(classpath)
    .arg(meta["mainClass"].as_str().unwrap_or("net.minecraft.client.main.Main"))
    .args(["--username", nick, "--version", "1.8.9", "--assetIndex", "1.8"])
    .args(["--uuid", "00000000000000000000000000000000", "--accessToken", "0"])
    .args(["--userProperties", "{}", "--userType", "legacy"])
    .arg("--gameDir")
    .arg(&onyx)
    .arg("--assetsDir")
    .arg(assets)
    .current_dir(&onyx)
    .stdin(Stdio::null())
    .stdout(log)
    .stderr(log_err);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Java non avviabile ({}): {e}. Indica il percorso di Java 8.", java.display()))?;
    // Intercetta i crash immediati.
    for _ in 0..20 {
        thread::sleep(Duration::from_millis(200));
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            if !status.success() {
                return Err(format!("Minecraft si è chiuso ({status}). Log: {}", log_path.display()));
            }
            return Ok("Minecraft chiuso".into());
        }
    }
    thread::spawn(move || child.wait());
    Ok("Minecraft avviato".into())
}

#[tauri::command]
async fn launch_minecraft(nickname: String, ram: u32, java_path: String) -> Res<String> {
    tauri::async_runtime::spawn_blocking(move || launch(nickname, ram, java_path))
        .await
        .map_err(|e| e.to_string())?
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![launch_minecraft])
        .run(tauri::generate_context!())
        .expect("errore avvio Onyx Client");
}
