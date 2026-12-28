# Onyx

## Compilare l’installer (Windows 10/11)
Servono Rust (rustup, toolchain MSVC), Visual Studio Build Tools “Sviluppo di applicazioni desktop con C++” e WebView2.

```powershell
cargo install tauri-cli --version "^2" --locked
# facoltativo, per il login Microsoft
$env:ONYX_MS_CLIENT_ID = "<ID applicazione Azure>"
cd src-tauri
cargo test --locked
cargo tauri build --bundles nsis
```

Installer: `src-tauri\target\release\bundle\nsis\`.

## Moduli in gioco (Right Shift)
Non c’è una mod da compilare: il launcher scarica al primo avvio mod pubblicate (versioni e hash in `src-tauri/src/preset.rs`).

## Click GUI (Right Shift)
Agente Java in `overlay/`, già compilato in `src-tauri/assets/onyx-overlay.jar`. Per ricompilarlo: `overlay/build.sh`.
