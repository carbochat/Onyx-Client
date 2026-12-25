#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod auth;
mod deps;
mod files;
mod install;
mod java;
mod preset;
mod util;

use files::Kind;
use std::{
    env, fs,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::Duration,
};
use tauri::{AppHandle, Emitter};
use tauri_plugin_dialog::DialogExt;
use std::sync::atomic::Ordering;
use util::*;

const OPTIONS: &str = "fancyGraphics:false\nrenderDistance:8\nao:0\nrenderClouds:false\nparticles:2\nenableVsync:false\nmaxFps:260\nuseVbo:true\nfboEnable:true\nmipmapLevels:0\nentityShadows:false\nanaglyph3d:false\n";

fn launch(app: &AppHandle, online: bool, nickname: String, ram: u32, java_path: String, java_mode: String) -> Res<String> {
    let status = |s: &str| {
        let _ = app.emit("status", s);
    };
    let mc = data_dir()?.join(".minecraft");
    let onyx = onyx_dir()?;
    let logs = onyx.join("logs");
    WARNINGS.store(0, Ordering::Relaxed);
    files::setup()?;
    let options = onyx.join("options.txt");
    if !options.exists() {
        if let Err(e) = fs::write(&options, OPTIONS) {
            warn("avvio", &err("Impossibile scrivere", &options, e));
        }
    }

    let session = if online {
        status("Verifico l'account Microsoft…");
        // Il prefisso AUTH: fa proporre alla UI il passaggio a offline.
        auth::refresh().map_err(|e| format!("AUTH:{e}"))?
    } else {
        let nick = nickname.trim();
        if nick.is_empty() || nick.len() > 16 || !nick.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err("Nickname non valido: 1-16 caratteri tra lettere, numeri e _".into());
        }
        // Offline solo per chi possiede il gioco.
        let installed = mc.join("versions").join("1.8.9").join("1.8.9.jar").is_file();
        if !installed && !auth::Auth::load().owned {
            return Err("Per giocare offline serve un accesso Microsoft riuscito almeno una volta, oppure la 1.8.9 installata dal launcher ufficiale".into());
        }
        auth::Session { name: nick.into(), uuid: "0".repeat(32), token: "0".into() }
    };

    let modern = install::is_modern(&java_mode, &onyx);
    // La cache di remapping non è condivisibile tra Ornithe e Legacy Fabric.
    let profile = if modern { "ornithe" } else { "legacy" };
    let last = onyx.join("profile.txt");
    if fs::read_to_string(&last).unwrap_or_default() != profile {
        let _ = fs::remove_dir_all(onyx.join(".fabric"));
        if let Err(e) = fs::write(&last, profile) {
            warn("avvio", &err("Impossibile scrivere", &last, e));
        }
    }
    let major = if modern { 25 } else { 8 };
    let java = java::ensure(major, &java_path, &mc, &onyx, &status)?;
    let game = install::prepare(&mc, &onyx, modern, &status)?;
    status("Avvio Minecraft…");
    let log_path = logs.join("latest.log");
    let output = fs::File::create(&log_path).map_err(|e| err("Impossibile creare", &log_path, e))?;
    let log_err = output.try_clone().map_err(|e| err("Impossibile aprire", &log_path, e))?;
    let classpath = env::join_paths(&game.classpath).map_err(|e| format!("Classpath non valido: {e}"))?;

    log("avvio", &format!("java={} mainClass={} profilo={profile}", java.display(), game.main_class));
    // Ogni argomento è passato separatamente: gli spazi nei percorsi non richiedono virgolette.
    let mut cmd = Command::new(&java);
    cmd.env_remove("JAVA_TOOL_OPTIONS").env_remove("_JAVA_OPTIONS").env_remove("JDK_JAVA_OPTIONS");
    cmd.args([
        "-Xms1G".to_string(),
        format!("-Xmx{}G", ram.clamp(2, 8)),
        "-XX:+UseG1GC".into(),
        "-XX:MaxGCPauseMillis=32".into(),
        "-XX:+ParallelRefProcEnabled".into(),
        "-XX:+DisableExplicitGC".into(),
    ])
    .args(&game.jvm_args)
    .args(modern.then_some("--enable-native-access=ALL-UNNAMED"))
    .args((!modern).then(|| format!("-Dfabric.modsFolder={}", onyx.join("mods-legacy").display())))
    .arg(format!("-Djava.library.path={}", game.natives.display()))
    .arg("-cp")
    .arg(classpath)
    .arg(&game.main_class)
    .args(&game.game_args)
    .args(["--username", &session.name, "--version", "1.8.9", "--assetIndex", "1.8"])
    .args(["--uuid", &session.uuid, "--accessToken", &session.token])
    .args(["--userProperties", "{}", "--userType", if online { "msa" } else { "legacy" }])
    .arg("--gameDir")
    .arg(&onyx)
    .arg("--assetsDir")
    .arg(&game.assets)
    .current_dir(&onyx)
    .stdin(Stdio::null())
    .stdout(output)
    .stderr(log_err);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Java non avviabile ({}): {e}", java.display()))?;
    for _ in 0..30 {
        thread::sleep(Duration::from_millis(200));
        if let Some(exit) = child.try_wait().map_err(|e| e.to_string())? {
            if !exit.success() {
                return Err(format!("Minecraft si è chiuso ({exit}). Log: {}", log_path.display()));
            }
            return Ok(with_warnings("Minecraft chiuso"));
        }
    }
    thread::spawn(move || match child.wait() {
        Ok(s) if !s.success() => log("gioco", &format!("chiuso con {s}")),
        Err(e) => log("gioco", &e.to_string()),
        _ => {}
    });
    Ok(with_warnings("Minecraft avviato"))
}

fn with_warnings(message: &str) -> String {
    match WARNINGS.load(Ordering::Relaxed) {
        0 => message.into(),
        n => format!("{message} ({n} avvisi, vedi launcher.log)"),
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn launch_minecraft(app: AppHandle, online: bool, nickname: String, ram: u32, java_path: String, java_mode: String) -> Res<String> {
    blocking(move || {
        launch(&app, online, nickname, ram, java_path, java_mode).inspect_err(|e| log("avvio", e))
    })
    .await
}

#[tauri::command]
fn account() -> Option<String> {
    let a = auth::Auth::load();
    a.logged_in().then_some(a.name)
}

#[tauri::command]
async fn ms_login(app: AppHandle) -> Res<String> {
    blocking(move || {
        auth::device_login(|code, url| {
            let _ = app.emit("device-code", (code, url));
        })
        .inspect_err(|e| log("auth", e))
    })
    .await
}

#[tauri::command]
fn ms_logout() -> Res<()> {
    auth::Auth::logout()
}

#[tauri::command]
fn list_files(kind: Kind) -> Res<Vec<files::Entry>> {
    files::list(kind)
}

#[tauri::command]
async fn add_files(kind: Kind, paths: Vec<PathBuf>) -> Res<usize> {
    blocking(move || files::add(kind, &paths)).await
}

#[tauri::command]
async fn pick_files(app: AppHandle, kind: Kind) -> Res<usize> {
    blocking(move || {
        let picked = app.dialog().file().add_filter(kind.ext(), &[kind.ext()]).blocking_pick_files();
        let paths: Vec<PathBuf> = picked.into_iter().flatten().filter_map(|f| f.into_path().ok()).collect();
        files::add(kind, &paths)
    })
    .await
}

#[tauri::command]
fn toggle_file(kind: Kind, name: String, enabled: bool) -> Res<()> {
    files::toggle(kind, &name, enabled)
}

#[tauri::command]
fn delete_file(kind: Kind, name: String) -> Res<()> {
    files::delete(kind, &name)
}

fn main() {
    std::panic::set_hook(Box::new(|p| log("panic", &p.to_string())));
    log("avvio", concat!("Onyx Client ", env!("CARGO_PKG_VERSION")));
    if let Err(e) = files::setup() {
        warn("avvio", &e);
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            launch_minecraft,
            account,
            ms_login,
            ms_logout,
            list_files,
            add_files,
            pick_files,
            toggle_file,
            delete_file
        ])
        .run(tauri::generate_context!())
        .expect("errore avvio Onyx Client");
}
