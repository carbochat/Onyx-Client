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

    let selection = settings::select_runtime(&java_mode, &java_path)?;
    let profile = selection.profile;
    let config = selection.config;
    let major = selection.java_major;
    let custom = selection.java_path;
    let manual = selection.manual;
    if !config.pre_launch.trim().is_empty() {
        status("Eseguo il comando pre-avvio…");
        let exit = settings::shell(&config.pre_launch, &onyx, &config.env)
            .status()
            .map_err(|e| format!("Comando pre-avvio non eseguibile: {e}"))?;
        if !exit.success() {
            return Err(format!("Comando pre-avvio fallito ({exit})"));
        }
    }
    let attempt = || -> Res<String> {
            // La cache di remapping non è condivisibile tra Ornithe e Legacy Fabric.
            let last = onyx.join("profile.txt");
            if fs::read_to_string(&last).unwrap_or_default() != profile {
                let _ = fs::remove_dir_all(onyx.join(".fabric"));
                let _ = fs::write(&last, profile);
            }
            let java = java::ensure(major, &custom, manual, &mc, &onyx, &status)?;
            let game = install::prepare(&mc, &onyx, profile, &status)?;
            let effective_loader = if profile == "ornithe" { "ornithe" } else { "legacy-fabric" };
            log("runtime", &format!(
                "javaw={} major={} effective_loader={effective_loader}",
                java.display(), major
            ));
            let _ = app.emit("runtime-ready", format!("1.8.9 · {} · Java {major}", if profile == "ornithe" { "Ornithe" } else { "Legacy Fabric" }));
            let classpath = env::join_paths(&game.classpath).map_err(|e| format!("Classpath non valido: {e}"))?;
            let mods_dir = onyx.join(if profile == "ornithe" { "mods" } else { "mods-legacy" });
            let jars: Vec<String> = files::list(if profile == "ornithe" { Kind::Mods } else { Kind::Legacy })?
                .into_iter()
                .filter(|m| m.enabled)
                .map(|m| m.name)
                .collect();
            log("avvio", &format!("profilo={profile} mainClass={}", game.main_class));
            log("mod", &format!("cartella={} attive={}: {}", mods_dir.display(), jars.len(), jars.join(", ")));
            // Le mod che farebbero abortire il loader restano su disco ma non in questo avvio.
            let skip = deps::check(&mods_dir, &onyx.join(format!("autodisabled{}.txt", if profile == "ornithe" { "" } else { "-legacy" })));
            let mods_dir = if skip.is_empty() {
                mods_dir
            } else {
                let staging = onyx.join("run-mods").join(profile);
                match deps::stage(&mods_dir, &staging, &skip) {
                    Ok(()) => staging,
                    Err(e) => {
                        warn("mod", &e);
                        mods_dir
                    }
                }
            };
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
            let jvm_preset: &[&str] = if major == 8 {
                &["-XX:+UseG1GC", "-XX:MaxGCPauseMillis=50", "-XX:+ParallelRefProcEnabled"]
            } else if major >= 25 {
                &["-XX:+UseG1GC", "-XX:MaxGCPauseMillis=32", "-XX:+ParallelRefProcEnabled", "-XX:+DisableExplicitGC"]
            } else if major >= 17 {
                &["-XX:+UseG1GC", "-XX:MaxGCPauseMillis=32", "-XX:+ParallelRefProcEnabled", "-XX:+DisableExplicitGC"]
            } else {
                &["-XX:+UseG1GC", "-XX:MaxGCPauseMillis=50"]
            };
            cmd.args([
                format!("-Xms{xms}M"),
                format!("-Xmx{xmx}M"),
            ])
            .args(jvm_preset)
            .args(&game.jvm_args)
            .args((major >= 24 && profile == "ornithe").then_some("--enable-native-access=ALL-UNNAMED"))
            .arg(format!("-Dfabric.modsFolder={}", mods_dir.display()))
            .arg(format!("-Djava.library.path={}", game.natives.display()))
            // Dopo i predefiniti, così gli argomenti utente hanno la precedenza.
            .args(settings::split_args(&config.jvm_args))
            // Questo requisito resta valido anche se gli argomenti utente lo ridefiniscono.
            .arg("-Djava.net.preferIPv4Stack=true")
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
            log("avvio", &format!("runtime major={major} effective_loader={effective_loader} preset JVM: {}", jvm_preset.join(" ")));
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
            })?;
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
            Ok(format!("{state} · {mods}"))
    };
    attempt()
        .map(|message| with_warnings(&message))
        .inspect_err(|e| error("avvio", e))
        .map_err(|e| format!("Avvio moddato fallito ({profile}), vanilla non avviato: {e}. Log in {}", logs.display()))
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
async fn pick_java(app: AppHandle) -> Res<String> {
    blocking(move || {
        app.dialog()
            .file()
            .add_filter("Java executable", &["exe"])
            .blocking_pick_file()
            .ok_or_else(|| "Nessun javaw.exe selezionato".to_string())?
            .into_path()
            .map(|p| p.to_string_lossy().into_owned())
            .map_err(|e| e.to_string())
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
            settings::runtime_info,
            pick_java,
            browser::search_mods,
            browser::install_mod,
            browser::force_install_mod,
            console::read_log,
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
