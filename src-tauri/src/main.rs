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
mod overlay;
mod java;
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

fn launch(app: &AppHandle, online: bool, nickname: String, ram: u32, gui: bool, boost: bool) -> Res<String> {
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
    let mut attempt = || -> Res<String> {
        let java = java::ensure(&onyx, &mc, &progress)?;
        let _ = app.emit("progress", None::<u32>);
        inst.java_path = java.to_string_lossy().into_owned();
        instances::save(&inst)?;
        let game = install::prepare(&mc, &onyx, &game_dir, &inst.loader, &status)?;
        let overlay = if gui { Some(overlay::install(&onyx)?) } else { None };
        let classpath = env::join_paths(game.classpath.iter().chain(overlay.iter())).map_err(|e| format!("Classpath non valido: {e}"))?;
        // La cache di Fabric contiene il gioco già convertito: se cambia loader o intermediary
        // (es. istanza usata prima con Ornithe) va ricreata, altrimenti il gioco va in crash.
        if inst.loader != "forge" {
            let key: Vec<String> = game
                .classpath
                .iter()
                .filter_map(|p| p.file_name()?.to_str().map(String::from))
                .filter(|n| n.contains("fabric-loader") || n.contains("intermediary"))
                .collect();
            let key = key.join("|");
            let marker = game_dir.join("loader.cache-key");
            if fs::read_to_string(&marker).unwrap_or_default() != key {
                let cache = game_dir.join(".fabric");
                if cache.exists() {
                    unlock(|| fs::remove_dir_all(&cache))
                        .map_err(|e| err("Chiudi Minecraft: impossibile ricreare la cache", &cache, e))?;
                    log("loader", "cache .fabric di un altro loader eliminata");
                }
                fs::write(&marker, &key).map_err(|e| err("Impossibile scrivere", &marker, e))?;
            }
        }
        let mods_dir = game_dir.join("mods");
        // Le mod inadatte a Java 8 o di un altro loader vengono elencate: decide l'utente.
        let bad = deps::incompatible(&mods_dir, 8, &inst.loader);
        if !bad.is_empty() {
            for (file, reason) in &bad {
                diagnostic(app, &inst, console::cause(reason), reason, Some(file), false);
            }
            let names: Vec<&str> = bad.iter().map(|b| b.0.as_str()).collect();
            return Err(format!("Rimuovi o disattiva queste mod incompatibili: {}", names.join(", ")));
        }
        // Ripara le dipendenze mancanti prima di disattivare qualcosa.
        for id in deps::missing(&mods_dir) {
            let slug = id.as_str();
            status(&format!("Riparo la dipendenza {slug}…"));
            if let Err(e) = tauri::async_runtime::block_on(browser::repair(slug)) {
                warn("riparazione", &format!("{slug}: {e}"));
            }
        }
        {
            let jars: Vec<String> = files::list(Kind::Mods)?.into_iter().filter(|m| m.enabled).map(|m| m.name).collect();
            log("avvio", &format!("istanza={} Java 8 mainClass={} overlay={}", inst.id, game.main_class, overlay.is_some()));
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
            // G1 con pause brevi: meno scatti durante il gioco. Tutti parametri validi su Java 8.
            if boost {
                cmd.args([
                    "-XX:+UseG1GC", "-XX:+ParallelRefProcEnabled", "-XX:MaxGCPauseMillis=50", "-XX:+UnlockExperimentalVMOptions",
                    "-XX:G1NewSizePercent=20", "-XX:G1ReservePercent=20", "-XX:G1HeapRegionSize=16M", "-XX:+DisableExplicitGC",
                ]);
            }
            cmd.args([format!("-Xms{xms}M"), format!("-Xmx{xmx}M")])
            .args(&game.jvm_args)
            .args(settings::split_args(&inst.jvm_flags))
            .args((inst.loader != "forge").then(|| format!("-Dfabric.modsFolder={}", mods_dir.display())))
            .arg(format!("-Djava.library.path={}", game.natives.display()))
            // Dopo i predefiniti, così gli argomenti utente hanno la precedenza.
            .args(java8_args(&config.jvm_args))
            .args(overlay.iter().flat_map(|jar| overlay::args(jar, &game_dir, &jars)))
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
                    let detail = watch::reason(&text);
                    let cause = console::cause(&detail);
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
                    let found = deps::culprit(&mods_dir, &text);
                    diagnostic(app, &inst, console::cause(&text), &e, found.as_ref().map(|f| f.0.as_str()), false);
                    return Err(e);
                }
            };
            // Verifica che ogni mod attiva compaia nell'elenco stampato dal loader.
            let mods = match watch::loaded_mods(&output) {
                Some((n, list)) => {
                    log("mod", &format!("il loader ha caricato {n} mod: {list}"));
                    let words: Vec<&str> = list.split_whitespace().collect();
                    let absent: Vec<String> =
                        deps::ids(&mods_dir).into_iter().filter(|(_, id)| !words.contains(&id.as_str())).map(|m| m.0).collect();
                    for file in &absent {
                        let cause = ("Il loader non l'ha caricata.", "Controlla la Console");
                        diagnostic(app, &inst, cause, "assente dall'elenco del loader", Some(file), false);
                    }
                    if absent.is_empty() {
                        format!("{}: tutte le {} mod attive caricate", inst.loader, jars.len())
                    } else {
                        format!("{}: MANCANO {} mod", inst.loader, absent.len())
                    }
                }
                None if inst.loader == "forge" => format!("forge: {} mod nella cartella", jars.len()),
                None => {
                    warn("mod", "il loader non ha stampato l'elenco delle mod");
                    format!("{}: caricamento delle {} mod NON verificato", inst.loader, jars.len())
                }
            };
            let started = fs::read(&output).is_ok_and(|b| String::from_utf8_lossy(&b).contains("with Fabric Loader"));
            if inst.loader != "forge" && !started {
                let cause = ("Fabric Loader non ha confermato l'avvio.", "Controlla la Console");
                diagnostic(app, &inst, cause, "riga \"with Fabric Loader\" assente dall'output", None, false);
            }
            let state = if window { "Minecraft aperto" } else { "Processo attivo, finestra non ancora rilevata" };
            Ok(format!("{state} · {mods}"))
        }
    };
    attempt()
        .map(|message| with_warnings(&message))
        .inspect_err(|e| error("avvio", e))
        .map_err(|e| format!("Avvio non riuscito: {e}"))
}

/// Toglie gli argomenti che Java 8 non riconosce e che lo farebbero uscire subito.
fn java8_args(line: &str) -> Vec<String> {
    const BAD: [&str; 8] = [
        "--add-opens", "--add-exports", "--add-modules", "--enable-native-access", "--illegal-native-access",
        "-XX:+UseZGC", "-XX:+UseShenandoahGC", "-XX:+UseCompactObjectHeaders",
    ];
    let mut out = Vec::new();
    let mut args = settings::split_args(line).into_iter();
    while let Some(arg) = args.next() {
        if BAD.iter().any(|b| arg == *b || arg.starts_with(&format!("{b}="))) {
            warn("java", &format!("argomento ignorato perché non valido su Java 8: {arg}"));
            // La forma con valore separato occupa due argomenti.
            if ["--add-opens", "--add-exports", "--add-modules"].contains(&arg.as_str()) {
                args.next();
            }
        } else {
            out.push(arg);
        }
    }
    out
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
async fn launch_minecraft(app: AppHandle, online: bool, nickname: String, ram: u32, gui: bool, boost: bool) -> Res<String> {
    blocking(move || {
        launch(&app, online, nickname, ram, gui, boost)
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
            settings::max_fps,
            browser::search_mods,
            browser::install_mod,
            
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
