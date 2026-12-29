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
const REDIRECT_URI: &str = "https://login.microsoftonline.com/common/oauth2/nativeclient";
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
    let id = option_env!("ONYX_MS_CLIENT_ID")
        .map(String::from)
        .filter(|s| !s.trim().is_empty())
        .or_else(saved)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "f7314163-83ce-4272-921d-ef5157ba3b21".to_string());
    Ok(id)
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

fn encode_query(params: &[(&str, &str)]) -> String {
    let mut out = String::new();
    for (i, (k, v)) in params.iter().enumerate() {
        if i > 0 {
            out.push('&');
        }
        out.push_str(k);
        out.push('=');
        for b in v.as_bytes() {
            match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    out.push(*b as char);
                }
                _ => out.push_str(&format!("%{:02X}", b)),
            }
        }
    }
    out
}

fn base64url(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i];
        let b1 = if i + 1 < bytes.len() { bytes[i + 1] } else { 0 };
        let b2 = if i + 2 < bytes.len() { bytes[i + 2] } else { 0 };
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if i + 1 < bytes.len() {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        }
        if i + 2 < bytes.len() {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        }
        i += 3;
    }
    out
}

fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    // Implementazione SHA-256 standalone per evitare dipendenze extra dal crate.
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h0] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h0.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h0 = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(h0);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn pkce_pair() -> (String, String) {
    let seed = format!("{:?}-{:?}-onyx-pkce", Instant::now(), std::process::id());
    let verifier = base64url(&sha256_bytes(seed.as_bytes()));
    let challenge = base64url(&sha256_bytes(verifier.as_bytes()));
    (verifier, challenge)
}

pub fn authorize_url(challenge: &str) -> Res<String> {
    let id = client_id()?;
    let qs = encode_query(&[
        ("client_id", id.as_str()),
        ("response_type", "code"),
        ("redirect_uri", REDIRECT_URI),
        ("scope", SCOPE),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
        ("prompt", "select_account"),
    ]);
    Ok(format!("{OAUTH}/authorize?{qs}"))
}

pub fn extract_code(input: &str) -> Res<String> {
    let raw = input.trim();
    if raw.is_empty() {
        return Err("URL o codice di autorizzazione mancante".into());
    }
    let query_part = raw.split('#').next().unwrap_or(raw);
    let candidate = if let Some(pos) = query_part.find("code=") {
        &query_part[pos + 5..]
    } else {
        query_part
    };
    let code = candidate.split('&').next().unwrap_or("").trim();
    if code.is_empty() {
        return Err("Codice OAuth non trovato".into());
    }
    Ok(code.to_string())
}

/// Microsoft -> Xbox Live -> XSTS -> Minecraft, poi salva.
fn minecraft(ms: &Value, fallback_refresh: Option<&str>) -> Res<Session> {
    let access = field(ms, "/access_token")?;
    let refresh = ms
        .pointer("/refresh_token")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .or(fallback_refresh)
        .ok_or_else(|| "Risposta di accesso incompleta (/refresh_token)".to_string())?;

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
    Auth { owned: true, name: session.name.clone(), uuid: session.uuid.clone(), refresh: seal(refresh)? }.save()?;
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

/// Scambia il codice OAuth (o URL di redirect `nativeclient`) con PKCE e completa il login.
pub fn exchange_code_login(code_or_url: &str, verifier: &str) -> Res<String> {
    let id = client_id()?;
    let code = extract_code(code_or_url)?;
    let (status, t) = body(agent().post(&format!("{OAUTH}/token")).send_form(&[
        ("client_id", id.as_str()),
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("redirect_uri", REDIRECT_URI),
        ("code_verifier", verifier),
        ("scope", SCOPE),
    ]))?;
    if status != 200 {
        let desc = t["error_description"].as_str().unwrap_or("errore");
        return Err(format!("Scambio codice fallito ({status}): {desc}"));
    }
    Ok(minecraft(&t, None)?.name)
}

/// Avvia il browser per Authorization Code + PKCE e restituisce `(authorize_url, verifier)`.
pub fn start_browser_login() -> Res<(String, String)> {
    let (verifier, challenge) = pkce_pair();
    let url = authorize_url(&challenge)?;
    open_browser(&url);
    Ok((url, verifier))
}

#[deprecated(note = "Bloccato da Microsoft per app consumer/desktop; usa start_browser_login + exchange_code_login")]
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
            return Ok(minecraft(&t, None)?.name);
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
    let previous_refresh = unseal(&saved.refresh)?;
    let (id, token) = (client_id()?, previous_refresh.clone());
    let (code, t) = body(agent().post(&format!("{OAUTH}/token")).send_form(&[
        ("grant_type", "refresh_token"),
        ("client_id", &id),
        ("refresh_token", &token),
        ("scope", SCOPE),
    ]))?;
    if code != 200 {
        return Err("Sessione scaduta: esci e accedi di nuovo".into());
    }
    minecraft(&t, Some(&previous_refresh))
}
```[cite: 1, 10]