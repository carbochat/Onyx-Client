use crate::util::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    process::Command,
    thread,
    time::{Duration, Instant},
};

const OAUTH: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0";
const SCOPE: &str = "XboxLive.signin offline_access";

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Auth {
    /// Possesso del gioco verificato almeno una volta.
    pub owned: bool,
    pub name: String,
    pub uuid: String,
    /// Refresh token, cifrato con DPAPI su Windows.
    refresh: String,
}

pub struct Session {
    pub name: String,
    pub uuid: String,
    pub token: String,
}

impl Auth {
    pub fn load() -> Self {
        onyx_dir()
            .ok()
            .and_then(|d| fs::read_to_string(d.join("auth.json")).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn logged_in(&self) -> bool {
        !self.refresh.is_empty()
    }

    fn save(&self) -> Res<()> {
        let dir = onyx_dir()?;
        mkdir(&dir)?;
        let path = dir.join("auth.json");
        let body = serde_json::to_string(self).map_err(|e| e.to_string())?;
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        use std::io::Write;
        opts.open(&path)
            .and_then(|mut f| f.write_all(body.as_bytes()))
            .map_err(|e| err("Impossibile scrivere", &path, e))
    }

    pub fn logout() -> Res<()> {
        let mut a = Self::load();
        a.refresh.clear();
        a.save()
    }
}

#[cfg(windows)]
fn dpapi(data: &[u8], protect: bool) -> Res<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    // SAFETY: input vive per tutta la chiamata; out è allocato da Windows e liberato qui.
    unsafe {
        let ok = if protect {
            CryptProtectData(&input, null(), null(), null(), null(), 0, &mut out)
        } else {
            CryptUnprotectData(&input, null_mut(), null(), null(), null(), 0, &mut out)
        };
        if ok == 0 {
            return Err("Cifratura Windows fallita: accedi di nuovo".into());
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(v)
    }
}

#[cfg(not(windows))]
fn dpapi(data: &[u8], _protect: bool) -> Res<Vec<u8>> {
    Ok(data.to_vec())
}

fn seal(token: &str) -> Res<String> {
    Ok(dpapi(token.as_bytes(), true)?.iter().map(|b| format!("{b:02x}")).collect())
}

fn unseal(hex: &str) -> Res<String> {
    let bytes: Option<Vec<u8>> = (0..hex.len())
        .step_by(2)
        .map(|i| hex.get(i..i + 2).and_then(|b| u8::from_str_radix(b, 16).ok()))
        .collect();
    let plain = dpapi(&bytes.ok_or("auth.json corrotto")?, false)?;
    String::from_utf8(plain).map_err(|_| "auth.json corrotto".into())
}

/// Client ID: variabile di build, altrimenti quello salvato dalla GUI.
fn client_id() -> Res<String> {
    let saved = || fs::read_to_string(onyx_dir().ok()?.join("client_id.txt")).ok();
    option_env!("ONYX_MS_CLIENT_ID")
        .map(String::from)
        .filter(|s| !s.trim().is_empty())
        .or_else(saved)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        // La UI riconosce SETUP e mostra la configurazione guidata.
       .or_else(|_| Ok("f7314163-83ce-4272-921d-ef5157ba3b21".to_string()))
}

pub fn save_client_id(id: &str) -> Res<()> {
    let id = id.trim();
    let valid = id.len() == 36
        && id.chars().enumerate().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() });
    if !valid {
        return Err("Client ID non valido: copia l'\"ID applicazione (client)\" dal portale Azure".into());
    }
    let dir = onyx_dir()?;
    mkdir(&dir)?;
    let path = dir.join("client_id.txt");
    fs::write(&path, id).map_err(|e| err("Impossibile scrivere", &path, e))
}

fn copy_to_clipboard(text: &str) {
    #[cfg(windows)]
    {
        use std::{io::Write, os::windows::process::CommandExt, process::Stdio};
        let child = Command::new("clip").stdin(Stdio::piped()).creation_flags(0x0800_0000).spawn();
        if let Ok(mut child) = child {
            if let Some(mut input) = child.stdin.take() {
                let _ = input.write_all(text.as_bytes());
            }
            let _ = child.wait();
        }
    }
    #[cfg(not(windows))]
    let _ = text;
}

/// Corpo JSON anche per le risposte di errore.
fn body(r: Result<ureq::Response, ureq::Error>) -> Res<(u16, Value)> {
    // Solo URL e codice: il corpo può contenere token.
    if let Err(ureq::Error::Status(code, r)) = &r {
        if !r.get_url().ends_with("/token") {
            log("auth", &format!("{} -> HTTP {code}", r.get_url()));
        }
    }
    match r {
        Ok(r) => Ok((r.status(), r.into_json().map_err(|e| e.to_string())?)),
        Err(ureq::Error::Status(code, r)) => Ok((code, r.into_json().unwrap_or(Value::Null))),
        Err(e) => Err(format!("Rete: {e}")),
    }
}

fn field(v: &Value, pointer: &str) -> Res<String> {
    v.pointer(pointer)
        .and_then(Value::as_str)
        .map(String::from)
        .ok_or_else(|| format!("Risposta di accesso incompleta ({pointer})"))
}

/// Microsoft -> Xbox Live -> XSTS -> Minecraft, poi salva.
fn minecraft(ms: &Value) -> Res<Session> {
    let access = field(ms, "/access_token")?;
    let refresh = field(ms, "/refresh_token")?;

    let (code, xbl) = body(agent().post("https://user.auth.xboxlive.com/user/authenticate").send_json(json!({
        "Properties": { "AuthMethod": "RPS", "SiteName": "user.auth.xboxlive.com", "RpsTicket": format!("d={access}") },
        "RelyingParty": "http://auth.xboxlive.com",
        "TokenType": "JWT"
    })))?;
    if code != 200 {
        return Err(format!("Accesso Xbox Live rifiutato ({code})"));
    }
    let (code, xsts) = body(agent().post("https://xsts.auth.xboxlive.com/xsts/authorize").send_json(json!({
        "Properties": { "SandboxId": "RETAIL", "UserTokens": [field(&xbl, "/Token")?] },
        "RelyingParty": "rp://api.minecraftservices.com/",
        "TokenType": "JWT"
    })))?;
    if code != 200 {
        return Err(match xsts["XErr"].as_u64() {
            Some(2148916233) => "Questo account Microsoft non ha un profilo Xbox".into(),
            Some(2148916238) => "Account minorenne: va aggiunto a un gruppo Famiglia".into(),
            other => format!("XSTS rifiutato ({code}, {other:?})"),
        });
    }
    let identity = format!("XBL3.0 x={};{}", field(&xbl, "/DisplayClaims/xui/0/uhs")?, field(&xsts, "/Token")?);
    let (code, mc) = body(
        agent()
            .post("https://api.minecraftservices.com/authentication/login_with_xbox")
            .send_json(json!({ "identityToken": identity })),
    )?;
    if code == 403 {
        return Err("Minecraft Services rifiuta il Client ID: l'app Azure deve essere approvata da Mojang".into());
    }
    if code != 200 {
        return Err(format!("Accesso Minecraft fallito ({code})"));
    }
    let token = field(&mc, "/access_token")?;
    let (code, profile) = body(
        agent()
            .get("https://api.minecraftservices.com/minecraft/profile")
            .set("Authorization", &format!("Bearer {token}"))
            .call(),
    )?;
    if code != 200 {
        return Err("Questo account non possiede Minecraft Java Edition".into());
    }
    let session = Session { name: field(&profile, "/name")?, uuid: field(&profile, "/id")?, token };
    Auth { owned: true, name: session.name.clone(), uuid: session.uuid.clone(), refresh: seal(&refresh)? }.save()?;
    Ok(session)
}

pub fn open_browser(url: &str) {
    if url.starts_with("https://") {
        open_url(url);
    }
}

/// Solo per URL costanti del launcher.
pub fn open_url(url: &str) {
    let _ = if cfg!(windows) {
        Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn()
    } else {
        Command::new("xdg-open").arg(url).spawn()
    };
}

pub fn device_login(show: impl Fn(&str, &str)) -> Res<String> {
    let id = client_id()?;
    let (code, d) = body(
        agent()
            .post(&format!("{OAUTH}/devicecode"))
            .send_form(&[("client_id", &id), ("scope", SCOPE)]),
    )?;
    if code != 200 {
        return Err(format!("Client ID rifiutato: {}", d["error_description"].as_str().unwrap_or("errore")));
    }
    let device = field(&d, "/device_code")?;
    let url = field(&d, "/verification_uri")?;
    show(&field(&d, "/user_code")?, &url);
    copy_to_clipboard(&field(&d, "/user_code")?);
    // `otc` precompila il codice nella pagina Microsoft.
    open_browser(&format!("{url}?otc={}", field(&d, "/user_code")?));

    let mut wait = d["interval"].as_u64().unwrap_or(5);
    let end = Instant::now() + Duration::from_secs(d["expires_in"].as_u64().unwrap_or(900));
    while Instant::now() < end {
        thread::sleep(Duration::from_secs(wait));
        let response = body(agent().post(&format!("{OAUTH}/token")).send_form(&[
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("client_id", &id),
            ("device_code", &device),
        ]));
        // Un errore di rete non annulla il codice: si riprova.
        let (code, t) = match response {
            Ok(r) => r,
            Err(e) => {
                log("auth", &e);
                continue;
            }
        };
        if code == 200 {
            return Ok(minecraft(&t)?.name);
        }
        match t["error"].as_str() {
            Some("authorization_pending") => {}
            Some("slow_down") => wait += 5,
            other => return Err(format!("Accesso annullato: {}", other.unwrap_or("errore"))),
        }
    }
    Err("Codice scaduto".into())
}

pub fn refresh() -> Res<Session> {
    let saved = Auth::load();
    if !saved.logged_in() {
        return Err("Accedi prima con Microsoft".into());
    }
    let (id, token) = (client_id()?, unseal(&saved.refresh)?);
    let (code, t) = body(agent().post(&format!("{OAUTH}/token")).send_form(&[
        ("grant_type", "refresh_token"),
        ("client_id", &id),
        ("refresh_token", &token),
        ("scope", SCOPE),
    ]))?;
    if code != 200 {
        return Err("Sessione scaduta: esci e accedi di nuovo".into());
    }
    minecraft(&t)
}
