#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod auth;
mod browser;
mod console;
mod settings;
mod deps;
mod files;
mod install;
mod instances;
mod loaders;
mod netcheck;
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

/// Pannello diagnostico in Home e Console.
fn diagnostic(app: &AppHandle, inst: &instances::Instance, (cause, action): (&str, &str), detail: &str, file: Option<&str>, disabled: bool) {
    let detail = console::redact(detail);
    error("diagnosi", &format!("{} Java {} [{}] {cause} {action}: {detail}", inst.id, inst.java_version, file.unwrap_or("-")));
    let _ = app.emit(
        "diagnostic",
        serde_json::json!({ "instance": inst.id, "java": inst.java_version, "cause": cause, "action": action, "detail": detail, "file": file, "disabled": disabled }),
    );
}

fn launch(app: &AppHandle, online: bool, nickname: String, ram: u32) -> Res<String> {
    let status = |s: &str| {
        let _ = app.emit("status", s);
    };
    let mc = data_dir()?.join(".minecraft");
    let onyx = onyx_dir()?;
    WARNINGS.store(0, Ordering::Relaxed);
    files::setup()?;
    let mut inst = instances::active()?;
    let game_dir = instances::dir()?;
    let logs = game_dir.join("logs");
    let options = game_dir.join("options.txt");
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

    let config = settings::load().global;
    if !config.pre_launch.trim().is_empty() {
        status("Eseguo il comando pre-avvio…");
        let exit = settings::shell(&config.pre_launch, &game_dir, &config.env)
            .status()
            .map_err(|e| format!("Comando pre-avvio non eseguibile: {e}"))?;
        if !exit.success() {
            return Err(format!("Comando pre-avvio fallito ({exit})"));
        }
    }
    let progress = |message: &str, percent: Option<u32>| {
        status(message);
        let _ = app.emit("progress", percent);
    };
    const RETRIES: u32 = 3;
    let mut attempt = || -> Res<String> {
        let major = inst.java_version;
        let java = java::ensure(major, &onyx, &mc, &progress)?;
        let _ = app.emit("progress", None::<u32>);
        inst.java_path = java.to_string_lossy().into_owned();
        instances::save(&inst)?;
        let game = install::prepare(&mc, &onyx, &game_dir, &inst.loader, major, &status)?;
        let classpath = env::join_paths(&game.classpath).map_err(|e| format!("Classpath non valido: {e}"))?;
        let mods_dir = game_dir.join("mods");
        let ornithe = inst.loader == "ornithe";
        // Java 8: le mod inadatte vengono elencate, decide l'utente.
        if !ornithe {
            let bad = deps::incompatible(&mods_dir, major, &inst.loader);
            if !bad.is_empty() {
                for (file, reason) in &bad {
                    diagnostic(app, &inst, console::cause(reason), reason, Some(file), false);
                }
                let names: Vec<&str> = bad.iter().map(|b| b.0.as_str()).collect();
                return Err(format!("Rimuovi o disattiva queste mod incompatibili: {}", names.join(", ")));
            }
        }
        // Ripara le dipendenze mancanti prima di disattivare qualcosa.
        for id in deps::missing(&mods_dir) {
            let slug = match id.as_str() {
                "oneconfigv1" => "oneconfig",
                s if s.starts_with("osl") => "osl",
                s => s,
            };
            status(&format!("Riparo la dipendenza {slug}…"));
            if let Err(e) = tauri::async_runtime::block_on(browser::repair(slug)) {
                warn("riparazione", &format!("{slug}: {e}"));
            }
        }
        let record = game_dir.join("autodisabled.txt");
        let mut removed = 0;
        for retry in 0..=RETRIES {
            status("Controllo le mod…");
            for (file, reason) in if ornithe { deps::preflight(&mods_dir, major, &record) } else { Vec::new() } {
                diagnostic(app, &inst, console::cause(&reason), &reason, Some(&file), true);
                removed += 1;
            }
            let jars: Vec<String> = files::list(Kind::Mods)?.into_iter().filter(|m| m.enabled).map(|m| m.name).collect();
            log("avvio", &format!("istanza={} Java {major} mainClass={}", inst.id, game.main_class));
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
            let xms = if config.xms_mb > 0 { config.xms_mb } else { 1024 }.min(xmx);
            cmd.args([
                format!("-Xms{xms}M"),
                format!("-Xmx{xmx}M"),
                "-XX:+UseG1GC".into(),
                "-XX:MaxGCPauseMillis=32".into(),
                "-XX:+ParallelRefProcEnabled".into(),
                "-XX:+DisableExplicitGC".into(),
            ])
            .args(&game.jvm_args)
            .args(settings::split_args(&inst.jvm_flags))
            .args((major >= 17).then_some("--enable-native-access=ALL-UNNAMED"))
            .args((inst.loader != "forge").then(|| format!("-Dfabric.modsFolder={}", mods_dir.display())))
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
            .arg(&game_dir)
            .arg("--assetsDir")
            .arg(&game.assets)
            .args(settings::split_args(&config.game_args))
            .current_dir(&game_dir);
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
            let output = logs.join("game.log");
            let (handle, mods_path, output_path, current) = (app.clone(), mods_dir.clone(), output.clone(), inst.clone());
            let (post, env, dir) = (config.post_exit.clone(), config.env.clone(), game_dir.clone());
            let window = watch::run(&mut cmd, &output, Duration::from_secs(180), Duration::from_secs(8), move |event| {
                let status = match event {
                    watch::Event::Network(line) => {
                        diagnostic(&handle, &current, console::cause(&line), &line, None, false);
                        for file in deps::network_mods(&mods_path) {
                            let cause = ("Questa mod modifica la rete.", "Prova a disattivarla");
                            diagnostic(&handle, &current, cause, "possibile causa del timeout", Some(&file), false);
                        }
                        return;
                    }
                    watch::Event::Exit(status) => status,
                };
                let text = console::redact(&fs::read(&output_path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default());
                // Il gioco scrive il token di sessione: non resta su disco.
                let _ = fs::write(&output_path, &text);
                if status.is_some_and(|s| !s.success()) {
                    let found = deps::culprit(&mods_path, &text);
                    let detail = found.as_ref().map(|f| f.1.clone()).unwrap_or_else(|| format!("{status:?}"));
                    let cause = console::cause(if found.is_some() { &detail } else { &text });
                    diagnostic(&handle, &current, cause, &detail, found.as_ref().map(|f| f.0.as_str()), false);
                }
                if !post.trim().is_empty() {
                    if let Err(e) = settings::shell(&post, &dir, &env).status() {
                        warn("post-exit", &e.to_string());
                    }
                }
            });
            let window = match window {
                Ok(window) => window,
                Err(e) if e == watch::CLEAN_EXIT => return Err(e),
                Err(e) => {
                    let text = fs::read(&output).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
                    let _ = fs::write(&output, console::redact(&text));
                    match deps::culprit(&mods_dir, &text) {
                        Some((file, line)) if ornithe && retry < RETRIES && deps::disable(&mods_dir, &file) => {
                            diagnostic(app, &inst, console::cause(&line), &line, Some(&file), true);
                            removed += 1;
                            status(&format!("Riavvio senza {file} ({}/{RETRIES})…", retry + 1));
                            continue;
                        }
                        found => {
                            diagnostic(app, &inst, console::cause(&text), &e, found.as_ref().map(|f| f.0.as_str()), false);
                            return Err(e);
                        }
                    }
                }
            };
            let mods = match watch::loaded_mods(&output) {
                Some((n, list)) => {
                    log("mod", &format!("il loader ha caricato {n} mod: {list}"));
                    format!("{}, {n} mod", inst.loader)
                }
                None => {
                    warn("mod", "il loader non ha stampato l'elenco delle mod");
                    format!("{}, elenco mod non rilevato", inst.loader)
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
        .map_err(|e| format!("Avvio non riuscito: {e}"))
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
async fn launch_minecraft(app: AppHandle, online: bool, nickname: String, ram: u32) -> Res<String> {
    blocking(move || {
        launch(&app, online, nickname, ram)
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
            browser::search_mods,
            browser::install_mod,
            browser::force_install_mod,
            console::read_log,
            console::diagnostic_report,
            console::mail_report,
            console::clear_log,
            ms_setup,
            ms_portal,
            ms_logout,
            list_files,
            files::open_folder,
            instances::list_instances,
            instances::select_instance,
            instances::clone_instance,
            netcheck::net_check,
            add_files,
            pick_files,
            toggle_file,
            delete_file
        ])
        .run(tauri::generate_context!())
        .expect("errore avvio Onyx Client");
}
