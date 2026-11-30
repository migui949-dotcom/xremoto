//! Autenticación Microsoft / Xbox Live.
//!
//! Flujo (igual que xal-node / Greenlight):
//!   1. OAuth device-code en login.microsoftonline.com  -> access+refresh token (scope xboxlive.signin)
//!   2. user.auth.xboxlive.com  (RpsTicket d=<access>)  -> token de usuario XBL
//!   3. xsts.auth.xboxlive.com  (RP gssv.xboxlive.com)   -> token XSTS
//!   4. xhome.gssv-play-prod.xboxlive.com/v2/login/user  -> gsToken + regiones
//!   5. login.live.com (scope PURPOSE_XBOX_CLOUD_CONSOLE_TRANSFER_TOKEN) -> LPT para /connect

use anyhow::{Context, Result, anyhow, bail};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CLIENT_ID: &str = "1f907974-e22b-4810-a9de-d9647380c97e";
const SCOPE: &str = "xboxlive.signin openid profile offline_access";

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Tokens {
    pub access_token: String,
    pub refresh_token: String,
    /// unix seconds
    pub expires_at: u64,
}

pub struct Auth {
    http: Client,
    path: PathBuf,
    pub tokens: Tokens,
}

#[derive(Clone)]
pub struct DeviceCode {
    pub user_code: String,
    pub uri: String,
    device_code: String,
    interval: u64,
    expires: u64,
}

/// Resultado del login de streaming.
pub struct StreamToken {
    pub gs_token: String,
    pub base_uri: String,
    pub regions: Vec<(String, String, bool)>,
}

impl Auth {
    pub fn token_path() -> PathBuf {
        crate::config::config_dir().join("tokens.json")
    }

    pub fn new(http: Client) -> Self {
        let path = Self::token_path();
        let tokens = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Auth { http, path, tokens }
    }

    pub fn has_login(&self) -> bool {
        !self.tokens.refresh_token.is_empty()
    }

    fn save(&self) -> Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let data = serde_json::to_string_pretty(&self.tokens)?;
        std::fs::write(&self.path, data)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }

    fn set_from_oauth(&mut self, v: &Value) -> Result<()> {
        self.tokens.access_token = v["access_token"].as_str().context("sin access_token")?.into();
        if let Some(r) = v["refresh_token"].as_str() {
            self.tokens.refresh_token = r.into();
        }
        self.tokens.expires_at = now() + v["expires_in"].as_u64().unwrap_or(3600);
        self.save()
    }

    /// Pide un código de dispositivo (paso 1 del login).
    pub fn device_code_start(&self) -> Result<DeviceCode> {
        let r: Value = self
            .http
            .post("https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode")
            .form(&[("client_id", CLIENT_ID), ("scope", SCOPE)])
            .send()?
            .error_for_status()?
            .json()?;
        Ok(DeviceCode {
            user_code: r["user_code"].as_str().context("sin user_code")?.to_string(),
            uri: r["verification_uri"].as_str().unwrap_or("https://microsoft.com/link").to_string(),
            device_code: r["device_code"].as_str().context("sin device_code")?.to_string(),
            interval: r["interval"].as_u64().unwrap_or(5),
            expires: now() + r["expires_in"].as_u64().unwrap_or(900),
        })
    }

    /// Espera (bloqueando) a que el usuario introduzca el código (paso 2 del login).
    pub fn device_code_wait(&mut self, dc: &DeviceCode) -> Result<()> {
        loop {
            std::thread::sleep(Duration::from_secs(dc.interval));
            if now() > dc.expires {
                bail!("el código ha caducado; vuelve a intentarlo");
            }
            let v: Value = self
                .http
                .post("https://login.microsoftonline.com/consumers/oauth2/v2.0/token")
                .form(&[
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                    ("client_id", CLIENT_ID),
                    ("device_code", dc.device_code.as_str()),
                ])
                .send()?
                .json()?;
            if v.get("access_token").is_some() {
                return self.set_from_oauth(&v);
            }
            match v["error"].as_str() {
                Some("authorization_pending") | Some("slow_down") => continue,
                other => bail!("error de login: {:?} {}", other, v["error_description"]),
            }
        }
    }

    /// Login interactivo en terminal.
    pub fn login_device_code(&mut self) -> Result<()> {
        let dc = self.device_code_start()?;
        println!("\n  Abre {}  e introduce el código:  {}\n", dc.uri, dc.user_code);
        println!("  Esperando a que inicies sesión...");
        self.device_code_wait(&dc)?;
        println!("  Sesión iniciada.");
        Ok(())
    }

    /// Cierra la sesión (borra los tokens guardados).
    pub fn logout(&mut self) -> Result<()> {
        self.tokens = Tokens::default();
        let _ = std::fs::remove_file(&self.path);
        Ok(())
    }

    /// Importa la sesión guardada por Greenlight (mismo client_id).
    pub fn import_greenlight(&mut self) -> Result<()> {
        let home = std::env::var("HOME")?;
        let candidates = [
            format!("{home}/.var/app/io.github.unknownskl.greenlight/config/greenlight-desktop/config.json"),
            format!("{home}/.config/greenlight-desktop/config.json"),
            format!("{home}/.config/Greenlight/config.json"),
        ];
        let file = candidates
            .iter()
            .find(|p| std::path::Path::new(p).exists())
            .context("no encuentro la configuración de Greenlight")?;
        let cfg: Value = serde_json::from_str(&std::fs::read_to_string(file)?)?;
        let store: Value = serde_json::from_str(cfg["user"]["tokenstore"].as_str().context("Greenlight no tiene sesión")?)?;
        let ut = &store["userToken"];
        self.tokens.refresh_token = ut["refresh_token"].as_str().context("sin refresh_token")?.into();
        self.tokens.access_token = String::new();
        self.tokens.expires_at = 0;
        self.save()?;
        // Fuerza un refresco para comprobar que funciona.
        self.user_access_token()?;
        Ok(())
    }

    /// Access token OAuth vigente (refresca si hace falta).
    pub fn user_access_token(&mut self) -> Result<String> {
        if !self.has_login() {
            bail!("no hay sesión; ejecuta `xremoto login`");
        }
        if self.tokens.expires_at > now() + 120 && !self.tokens.access_token.is_empty() {
            return Ok(self.tokens.access_token.clone());
        }
        let v: Value = self
            .http
            .post("https://login.microsoftonline.com/consumers/oauth2/v2.0/token")
            .form(&[
                ("client_id", CLIENT_ID),
                ("grant_type", "refresh_token"),
                ("refresh_token", self.tokens.refresh_token.as_str()),
                ("scope", SCOPE),
            ])
            .send()?
            .json()?;
        if v.get("access_token").is_none() {
            bail!("no se pudo refrescar la sesión ({}); ejecuta `xremoto login`", v["error"]);
        }
        self.set_from_oauth(&v)?;
        Ok(self.tokens.access_token.clone())
    }

    fn xbl_post(&self, url: &str, body: Value) -> Result<Value> {
        let resp = self
            .http
            .post(url)
            .header("x-xbl-contract-version", "1")
            .header("Cache-Control", "no-cache")
            .header("Origin", "https://www.xbox.com")
            .header("Referer", "https://www.xbox.com/")
            .json(&body)
            .send()?;
        let status = resp.status();
        let text = resp.text()?;
        if !status.is_success() {
            bail!("{url} -> {status}: {text}");
        }
        Ok(serde_json::from_str(&text)?)
    }

    fn xsts_token(&mut self, relying_party: &str) -> Result<String> {
        Ok(self.xsts(relying_party)?["Token"].as_str().context("sin token XSTS")?.to_string())
    }

    /// Cabecera `XBL3.0 x=uhs;token` para las APIs web de Xbox Live (SmartGlass, etc).
    pub fn xbl3_header(&mut self) -> Result<String> {
        let v = self.xsts("http://xboxlive.com")?;
        let uhs = v["DisplayClaims"]["xui"][0]["uhs"].as_str().context("sin uhs")?;
        Ok(format!("XBL3.0 x={uhs};{}", v["Token"].as_str().context("sin token")?))
    }

    fn xsts(&mut self, relying_party: &str) -> Result<Value> {
        let access = self.user_access_token()?;
        let user = self.xbl_post(
            "https://user.auth.xboxlive.com/user/authenticate",
            json!({
                "Properties": {"AuthMethod": "RPS", "RpsTicket": format!("d={access}"), "SiteName": "user.auth.xboxlive.com"},
                "RelyingParty": "http://auth.xboxlive.com",
                "TokenType": "JWT"
            }),
        )?;
        let user_token = user["Token"].as_str().context("sin token XBL")?;
        let xsts = self.xbl_post(
            "https://xsts.auth.xboxlive.com/xsts/authorize",
            json!({
                "Properties": {"SandboxId": "RETAIL", "UserTokens": [user_token]},
                "RelyingParty": relying_party,
                "TokenType": "JWT"
            }),
        )?;
        Ok(xsts)
    }

    /// gsToken para `offering` ("xhome" para consola propia, "xgpuweb" para la nube).
    pub fn stream_token(&mut self, offering: &str) -> Result<StreamToken> {
        let xsts = self.xsts_token("http://gssv.xboxlive.com/")?;
        let resp = self
            .http
            .post(format!("https://{offering}.gssv-play-prod.xboxlive.com/v2/login/user"))
            .header("x-gssv-client", "XboxComBrowser")
            .header("Cache-Control", "no-store, must-revalidate, no-cache")
            .json(&json!({"token": xsts, "offeringId": offering}))
            .send()?;
        let status = resp.status();
        let text = resp.text()?;
        if !status.is_success() {
            bail!("login de streaming ({offering}) -> {status}: {text}");
        }
        let v: Value = serde_json::from_str(&text)?;
        let gs_token = v["gsToken"].as_str().context("sin gsToken")?.to_string();
        let mut regions = Vec::new();
        for r in v["offeringSettings"]["regions"].as_array().into_iter().flatten() {
            regions.push((
                r["name"].as_str().unwrap_or("").to_string(),
                r["baseUri"].as_str().unwrap_or("").to_string(),
                r["isDefault"].as_bool().unwrap_or(false),
            ));
        }
        let base_uri = regions
            .iter()
            .find(|r| r.2)
            .or(regions.first())
            .map(|r| r.1.clone())
            .ok_or_else(|| anyhow!("sin regiones de streaming"))?;
        Ok(StreamToken { gs_token, base_uri, regions })
    }

    /// Token LPT que se envía a /connect cuando la sesión está ReadyToConnect.
    pub fn lpt_token(&mut self) -> Result<String> {
        self.user_access_token()?;
        let scope = "service::http://Passport.NET/purpose::PURPOSE_XBOX_CLOUD_CONSOLE_TRANSFER_TOKEN";
        let v: Value = self
            .http
            .post("https://login.live.com/oauth20_token.srf")
            .form(&[
                ("client_id", CLIENT_ID),
                ("scope", scope),
                ("grant_type", "refresh_token"),
                ("refresh_token", self.tokens.refresh_token.as_str()),
            ])
            .send()?
            .json()?;
        Ok(v["access_token"].as_str().context(format!("sin LPT: {}", v["error"]))?.to_string())
    }
}
