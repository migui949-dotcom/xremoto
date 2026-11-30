//! Cliente REST de gssv (xHome / xCloud): consolas, sesión, SDP, ICE, keepalive.

use anyhow::{Context, Result, bail};
use reqwest::blocking::{Client, RequestBuilder};
use serde_json::{Value, json};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Home,
    Cloud,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Home => "home",
            Kind::Cloud => "cloud",
        }
    }
}

pub struct Console {
    pub name: String,
    pub server_id: String,
    pub power_state: String,
    pub console_type: String,
}

pub struct Api {
    http: Client,
    base: String,
    token: String,
    kind: Kind,
    res: (u32, u32),
}

pub struct Session {
    pub path: String,
}

#[derive(Debug, Clone)]
pub struct RemoteCandidate {
    pub candidate: String,
}

fn device_info(width: u32, height: u32) -> String {
    json!({
        "appInfo": {"env": {
            "clientAppId": "www.xbox.com", "clientAppType": "browser",
            "clientAppVersion": "26.1.97", "clientSdkVersion": "10.3.7",
            "httpEnvironment": "prod", "sdkInstallId": ""
        }},
        "dev": {
            "hw": {"make": "Microsoft", "model": "unknown", "sdktype": "web"},
            // os.name=windows desbloquea 1080p; android limita a 720p
            "os": {"name": if height >= 1080 { "windows" } else { "android" }, "ver": "22631.2715", "platform": "desktop"},
            "displayInfo": {
                "dimensions": {"widthInPixels": width, "heightInPixels": height},
                "pixelDensity": {"dpiX": 1, "dpiY": 1}
            },
            "browser": {"browserName": "chrome", "browserVersion": "130.0"}
        }
    })
    .to_string()
}

impl Api {
    pub fn new(http: Client, base_uri: &str, token: &str, kind: Kind) -> Self {
        Api { http, base: base_uri.trim_end_matches('/').to_string(), token: token.into(), kind, res: (1920, 1080) }
    }

    pub fn set_resolution(&mut self, w: u32, h: u32) {
        self.res = (w, h);
    }

    fn req(&self, b: RequestBuilder) -> RequestBuilder {
        b.bearer_auth(&self.token)
            .header("X-Gssv-Client", "XboxComBrowser")
            .header("Accept", "application/json")
            .header("X-MS-Device-Info", device_info(self.res.0, self.res.1))
    }

    fn get(&self, path: &str) -> Result<(u16, String)> {
        let r = self.req(self.http.get(format!("{}{}", self.base, path))).send()?;
        let s = r.status().as_u16();
        Ok((s, r.text()?))
    }

    fn post(&self, path: &str, body: Value) -> Result<(u16, String)> {
        let r = self.req(self.http.post(format!("{}{}", self.base, path))).json(&body).send()?;
        let s = r.status().as_u16();
        Ok((s, r.text()?))
    }

    fn ok_json(path: &str, (s, t): (u16, String)) -> Result<Value> {
        if !(200..300).contains(&s) {
            bail!("{path} -> HTTP {s}: {t}");
        }
        if t.trim().is_empty() {
            return Ok(Value::Null);
        }
        Ok(serde_json::from_str(&t)?)
    }

    pub fn consoles(&self) -> Result<Vec<Console>> {
        let v = Self::ok_json("/v6/servers/home", self.get("/v6/servers/home")?)?;
        Ok(v["results"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| Console {
                name: c["deviceName"].as_str().unwrap_or("?").into(),
                server_id: c["serverId"].as_str().unwrap_or("").into(),
                power_state: c["powerState"].as_str().unwrap_or("?").into(),
                console_type: c["consoleType"].as_str().unwrap_or("?").into(),
            })
            .collect())
    }

    /// Crea la sesión. `target` = serverId (home) o titleId (cloud).
    pub fn start(&self, target: &str, locale: &str) -> Result<Session> {
        let path = format!("/v5/sessions/{}/play", self.kind.as_str());
        let tz = 60; // minutos; el servidor solo lo usa para la UI
        let body = json!({
            "clientSessionId": "",
            "titleId": if self.kind == Kind::Cloud { target } else { "" },
            "systemUpdateGroup": "",
            "settings": {
                "nanoVersion": "V3;WebrtcTransport.dll",
                "enableOptionalDataCollection": false,
                "enableTextToSpeech": false,
                "highContrast": 0,
                "locale": locale,
                "useIceConnection": false,
                "timezoneOffsetMinutes": tz,
                "sdkType": "web",
                "osName": if self.res.1 >= 1080 { "windows" } else { "android" }
            },
            "serverId": if self.kind == Kind::Home { target } else { "" },
            "fallbackRegionNames": []
        });
        let v = Self::ok_json(&path, self.post(&path, body)?)?;
        let sp = v["sessionPath"].as_str().context("sin sessionPath")?;
        Ok(Session { path: format!("/{}", sp.trim_start_matches('/')) })
    }

    pub fn state(&self, s: &Session) -> Result<Value> {
        let p = format!("{}/state", s.path);
        Self::ok_json(&p, self.get(&p)?)
    }

    pub fn connect(&self, s: &Session, lpt: &str) -> Result<()> {
        let p = format!("{}/connect", s.path);
        Self::ok_json(&p, self.post(&p, json!({"userToken": lpt}))?)?;
        Ok(())
    }

    /// Espera a que la consola esté lista (Provisioned).
    pub fn wait_provisioned(&self, s: &Session, mut lpt: impl FnMut() -> Result<String>) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(120);
        let mut connected = false;
        loop {
            let st = self.state(s)?;
            let state = st["state"].as_str().unwrap_or("");
            log::info!("estado de sesión: {state}");
            match state {
                "Provisioned" => return Ok(()),
                "ReadyToConnect" if !connected => {
                    self.connect(s, &lpt()?)?;
                    connected = true;
                }
                "Failed" => {
                    let code = st["errorDetails"]["code"].as_str().unwrap_or("");
                    if code == "WNSError" {
                        bail!(
                            "La Xbox no responde a Xbox Live (WNSError).\n\n\
                             Suele pasar si se está actualizando, si acaba de entrar en reposo o si perdió la conexión.\n\
                             Enciéndela con el mando, espera un minuto y vuelve a intentarlo."
                        );
                    }
                    bail!("La consola rechazó la sesión: {}", st["errorDetails"]);
                }
                _ => {}
            }
            if Instant::now() > deadline {
                bail!("tiempo de espera agotado ({state})");
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    /// Envía una oferta y espera la respuesta (pollea mientras devuelva 204).
    fn exchange(&self, path: &str, body: Value) -> Result<Value> {
        Self::ok_json(path, self.post(path, body)?)?;
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let (s, t) = self.get(path)?;
            if s == 200 && !t.trim().is_empty() {
                let v: Value = serde_json::from_str(&t)?;
                if let Some(err) = v.get("errorDetails").filter(|e| !e.is_null()) {
                    if !err["code"].is_null() {
                        bail!("{path}: {err}");
                    }
                }
                let inner = v["exchangeResponse"].as_str().context("sin exchangeResponse")?;
                return Ok(serde_json::from_str(inner)?);
            }
            if !(200..300).contains(&s) {
                bail!("{path} -> HTTP {s}: {t}");
            }
            if Instant::now() > deadline {
                bail!("{path}: sin respuesta");
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    pub fn sdp(&self, s: &Session, offer: &str) -> Result<String> {
        let body = json!({
            "messageType": "offer",
            "sdp": offer,
            "requestId": "1",
            "configuration": {
                "chatConfiguration": {
                    "bytesPerSample": 2, "expectedClipDurationMs": 20,
                    "format": {"codec": "opus", "container": "webm"},
                    "numChannels": 1, "sampleFrequencyHz": 24000
                },
                "chat": {"minVersion": 1, "maxVersion": 1},
                "control": {"minVersion": 1, "maxVersion": 3},
                "input": {"minVersion": 1, "maxVersion": 8},
                "message": {"minVersion": 1, "maxVersion": 1}
            }
        });
        let v = self.exchange(&format!("{}/sdp", s.path), body)?;
        if v["status"].as_str().is_some_and(|st| st != "success") {
            bail!("SDP rechazado: {v}");
        }
        Ok(v["sdp"].as_str().context("respuesta SDP sin sdp")?.to_string())
    }

    pub fn ice(&self, s: &Session, local: &[String]) -> Result<Vec<RemoteCandidate>> {
        let cands: Vec<Value> = local
            .iter()
            .map(|c| json!({"candidate": c, "sdpMLineIndex": 0, "sdpMid": "0"}))
            .collect();
        let v = self.exchange(
            &format!("{}/ice", s.path),
            json!({"messageType": "iceCandidate", "candidate": cands}),
        )?;
        let mut out = Vec::new();
        for c in v.as_array().into_iter().flatten() {
            let Some(line) = c["candidate"].as_str() else { continue };
            let line = line.trim().trim_start_matches("a=");
            if line == "end-of-candidates" || line.is_empty() {
                continue;
            }
            // Teredo (2001::/32): la consola anuncia una IPv6 teredo; derivamos la IPv4 pública.
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() > 5 {
                if let Ok(v6) = parts[4].parse::<Ipv6Addr>() {
                    if let Some((ip, port)) = teredo(&v6) {
                        out.push(RemoteCandidate { candidate: format!("candidate:10 1 UDP 1 {ip} 9002 typ host") });
                        out.push(RemoteCandidate { candidate: format!("candidate:11 1 UDP 1 {ip} {port} typ host") });
                    }
                }
            }
            out.push(RemoteCandidate { candidate: line.to_string() });
        }
        Ok(out)
    }

    pub fn keepalive(&self, s: &Session) -> Result<()> {
        let p = format!("{}/keepalive", s.path);
        Self::ok_json(&p, self.post(&p, json!({}))?)?;
        Ok(())
    }

    pub fn stop(&self, s: &Session) -> Result<()> {
        let r = self.req(self.http.delete(format!("{}{}", self.base, s.path))).send()?;
        log::info!("sesión cerrada: {}", r.status());
        Ok(())
    }
}

/// Enciende la consola (comando SmartGlass Power/WakeUp).
pub fn wake_console(http: &Client, xbl3: &str, server_id: &str) -> Result<()> {
    let r = http
        .post("https://xccs.xboxlive.com/commands")
        .header("Authorization", xbl3)
        .header("x-xbl-contract-version", "4")
        .header("skillplatform", "RemoteManagement")
        .json(&json!({
            "destination": "Xbox", "type": "Power", "command": "WakeUp",
            "sessionId": uuid::Uuid::new_v4().to_string(),
            "sourceId": "com.microsoft.smartglass",
            "parameters": [], "linkedXboxId": server_id
        }))
        .send()?;
    let s = r.status();
    let t = r.text()?;
    if !s.is_success() {
        bail!("no se pudo encender la consola: HTTP {s}: {t}");
    }
    log::debug!("WakeUp: {t}");
    let v: Value = serde_json::from_str(&t).unwrap_or_default();
    if let Some(code) = v["status"]["errorCode"].as_str().filter(|c| *c != "OK") {
        bail!(
            "Xbox Live no puede contactar con la consola ({code}). Enciéndela a mano y comprueba que \
             tiene «Modo de energía: Suspensión» y «Habilitar funciones remotas» activados."
        );
    }
    Ok(())
}

/// Decodifica una dirección Teredo (2001:0000:server:flags:port^ffff:client^ffffffff).
fn teredo(a: &Ipv6Addr) -> Option<(Ipv4Addr, u16)> {
    let s = a.segments();
    if s[0] != 0x2001 || s[1] != 0 {
        return None;
    }
    let port = !s[5];
    let ip = !((s[6] as u32) << 16 | s[7] as u32);
    Some((Ipv4Addr::from(ip), port))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn teredo_rfc_example() {
        // RFC 4380: cliente 192.0.2.45:40000 -> 2001:0:4136:e378:8000:63bf:3fff:fdd2
        let a: Ipv6Addr = "2001:0:4136:e378:8000:63bf:3fff:fdd2".parse().unwrap();
        assert_eq!(teredo(&a), Some((Ipv4Addr::new(192, 0, 2, 45), 40000)));
    }
}
