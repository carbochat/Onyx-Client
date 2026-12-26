#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod auth;
mod browser;
mod console;
mod settings;
mod deps;
mod files;
mod install;
mod java;
mod preset;
mod util;
mod watch;

use files::Kind;
use std::{
    env, fs,
    path::PathBuf,
    process::Command,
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

    let runtime = java::runtime_info(java_mode, java_path);
    let profile = if runtime.loader == "ornithe" { "ornithe" } else { "legacy" };
    let config = settings::effective(profile);
    if !config.pre_launch.trim().is_empty() {
        status("Eseguo il comando pre-avvio…");
        let exit = settings::shell(&config.pre_launch, &onyx, &config.env)
            .status()
            .map_err(|e| format!("Comando pre-avvio non eseguibile: {e}"))?;
        if !exit.success() {
            return Err(format!("Comando pre-avvio fallito ({exit})"));
        }
    }
    let report = |file: &str, reason: &str| {
        error("isolamento", &format!("mod disattivata: {file} — {reason}"));
        let _ = app.emit("disabled", (file, reason));
    };
    const RETRIES: u32 = 3;
    let attempt = || -> Res<String> {
        // La cache di remapping non è condivisibile tra Ornithe e Legacy Fabric.
        let last = onyx.join("profile.txt");
        if fs::read_to_string(&last).unwrap_or_default() != profile {
            let _ = fs::remove_dir_all(onyx.join(".fabric"));
            let _ = fs::write(&last, profile);
        }
        let required = if profile == "ornithe" { 25 } else { 8 };
        let java = java::ensure(required, &runtime.custom, &mc, &onyx, &status)?;
        let major = java::major_of(&java.to_string_lossy()).unwrap_or(runtime.java);
        let game = install::prepare(&mc, &onyx, profile, &status)?;
        let classpath = env::join_paths(&game.classpath).map_err(|e| format!("Classpath non valido: {e}"))?;
        let mods_dir = onyx.join(if profile == "ornithe" { "mods" } else { "mods-legacy" });
        let record = onyx.join(format!("autodisabled{}.txt", if profile == "ornithe" { "" } else { "-legacy" }));
        let mut removed = 0;
        for retry in 0..=RETRIES {
            status("Controllo le mod…");
            for (file, reason) in deps::preflight(&mods_dir, major, &record) {
                report(&file, &reason);
                removed += 1;
            }
            let jars: Vec<String> = files::list(if profile == "ornithe" { Kind::Mods } else { Kind::Legacy })?
                .into_iter()
                .filter(|m| m.enabled)
                .map(|m| m.name)
                .collect();
            log("avvio", &format!("profilo={profile} java={major} mainClass={}", game.main_class));
            log("mod", &format!("cartella={} attive={}: {}", mods_dir.display(), jars.len(), jars.join(", ")));
            let wrapper = settings::split_args(&config.wrapper);
            let mut cmd = match wrapper.split_first() {
                Some((program, args)) => {
                    let mut c = Command::new(program);
                    c.args(args).arg(&java);
                    c
                }
                None => Command::new(&java),
            };
            cmd.env_remove("JAVA_TOOL_OPTIONS").env_remove("_JAVA_OPTIONS").env_remove("JDK_JAVA_OPTIONS");
            cmd.envs(settings::env_pairs(&config.env));
            let xmx = if config.xmx_mb > 0 { config.xmx_mb.max(512) } else { ram.clamp(2, 8) * 1024 };
            let xms = if config.xms_mb > 0 { config.xms_mb } else { 512 }.min(xmx);
            cmd.args([
                format!("-Xms{xms}M"),
                format!("-Xmx{xmx}M"),
                "-Djava.net.preferIPv4Stack=true".into(),
                "-XX:+UseG1GC".into(),
                "-XX:MaxGCPauseMillis=32".into(),
                "-XX:+ParallelRefProcEnabled".into(),
                "-XX:+DisableExplicitGC".into(),
            ])
            .args(&game.jvm_args)
            .args((major >= 17).then_some("--enable-native-access=ALL-UNNAMED"))
            .arg(format!("-Dfabric.modsFolder={}", mods_dir.display()))
            .arg(format!("-Djava.library.path={}", game.natives.display()))
            // Dopo i predefiniti, così gli argomenti utente hanno la precedenza.
            .args(settings::split_args(&config.jvm_args))
            .arg("-cp")
            .arg(&classpath)
            .arg(&game.main_class)
            .args(&game.game_args)
            .args(["--username", &session.name, "--version", "1.8.9", "--assetIndex", "1.8"])
            .args(["--uuid", &session.uuid, "--accessToken", &session.token])
            .args(["--userProperties", "{}", "--userType", if online { "msa" } else { "legacy" }])
            .arg("--gameDir")
            .arg(&onyx)
            .arg("--assetsDir")
            .arg(&game.assets)
            .args(settings::split_args(&config.game_args))
            .current_dir(&onyx);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
            }
            // Il token di sessione non finisce mai nel log.
            let mut hide = false;
            let shown: Vec<String> = cmd
                .get_args()
                .map(|a| {
                    let a = a.to_string_lossy();
                    let out = if hide { "***".into() } else { format!("{a:?}") };
                    hide = a == "--accessToken";
                    out
                })
                .collect();
            log("avvio", &format!("javaw={}", java.display()));
            log("avvio", &format!("programma={:?} args={}", cmd.get_program(), shown.join(" ")));
            status("Avvio Java, attendo la finestra di Minecraft…");
            // logs/latest.log è di log4j: l'output del processo va in un file separato.
            let output = logs.join(format!("game-{profile}.log"));
            let (post, env, dir) = (config.post_exit.clone(), config.env.clone(), onyx.clone());
            let window = watch::run(&mut cmd, &output, Duration::from_secs(180), Duration::from_secs(8), move || {
                if !post.trim().is_empty() {
                    if let Err(e) = settings::shell(&post, &dir, &env).status() {
                        warn("post-exit", &e.to_string());
                    }
                }
            });
            let window = match window {
                Ok(window) => window,
                Err(e) => {
                    error("avvio", &e);
                    let text = fs::read(&output).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
                    match deps::culprit(&mods_dir, &text).filter(|_| retry < RETRIES) {
                        Some((file, reason)) if deps::disable(&mods_dir, &file) => {
                            report(&file, &reason);
                            removed += 1;
                            status(&format!("Riavvio senza {file} ({}/{RETRIES})…", retry + 1));
                            continue;
                        }
                        _ => return Err(e),
                    }
                }
            };
            let mods = match watch::loaded_mods(&output) {
                Some((n, list)) => {
                    log("mod", &format!("il loader ha caricato {n} mod: {list}"));
                    format!("loader {profile}, {n} mod")
                }
                None => {
                    warn("mod", "il loader non ha stampato l'elenco delle mod");
                    format!("loader {profile}, elenco mod non rilevato")
                }
            };
            let state = if window { "Minecraft aperto" } else { "Processo attivo, finestra non ancora rilevata" };
            let note = if removed > 0 { format!(" · {removed} mod disattivate") } else { String::new() };
            return Ok(format!("{state} · {mods}{note}"));
        }
        Err("Troppi tentativi di avvio falliti".into())
    };
    attempt()
        .map(|message| with_warnings(&message))
        .inspect_err(|e| error("avvio", e))
        .map_err(|e| format!("Avvio moddato fallito ({profile}): {e}. Dettagli nella Console"))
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
        launch(&app, online, nickname, ram, java_path, java_mode)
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
        .inspect_err(|e| error("auth", e))
    })
    .await
}

#[tauri::command]
fn ms_setup(client_id: String) -> Res<()> {
    auth::save_client_id(&client_id)
}

#[tauri::command]
fn ms_portal() {
    auth::open_browser("https://portal.azure.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade");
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
    files::toggle(kind, &name, enabled).inspect_err(|e| log("mod", e))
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
            settings::get_settings,
            settings::save_settings,
            settings::storage_info,
            settings::clear_cache,
            settings::detect_java,
            browser::search_mods,
            browser::install_mod,
            browser::force_install_mod,
            console::read_log,
            java::runtime_info,
            console::clear_log,
            ms_setup,
            ms_portal,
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
