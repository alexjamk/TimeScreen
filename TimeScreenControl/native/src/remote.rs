use super::*;
use sha2::{Digest, Sha256};
use std::io::Read;
pub fn code(s: &V, stamp: i64) -> Result<String> {
    let secret = hex::decode(s["pairing_secret"].as_str().context("secret")?)?;
    let h = mac(&secret, &(stamp / 60).to_be_bytes());
    Ok(format!(
        "{:06}",
        u32::from_be_bytes(h[28..].try_into()?) % 1000000
    ))
}
pub fn enable(name: &str, on: bool) -> Result<()> {
    locked("remote_state.lock", || {
        let mut s = read("remote_state.json")?;
        if on && s["device_id"].is_null() {
            s = json!({"device_id":uuid::Uuid::new_v4().to_string(),"device_token":hex::encode(random()),"pairing_secret":hex::encode(random()),"known_revision":0});
        }
        s["enabled"] = json!(on);
        if on {
            s["device_name"] = json!(name);
            s["registered"] = json!(false)
        }
        write("remote_state.json", &s)
    })
}
fn request(s: &V, action: &str, payload: V) -> Result<V> {
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(std::time::Duration::from_secs(12))
        .tls_connector(std::sync::Arc::new(native_tls::TlsConnector::new()?))
        .build();
    let mut req = agent
        .post(&format!("https://time.k-alex.ru/api.php?action={action}"))
        .set("Content-Type", "application/json");
    if action != "device-register" {
        req = req.set(
            "Authorization",
            &format!(
                "Bearer {}.{}",
                s["device_id"].as_str().context("id")?,
                s["device_token"].as_str().context("token")?
            ),
        )
    }
    let mut buf = Vec::new();
    req.send_string(&payload.to_string())?
        .into_reader()
        .take(1048577)
        .read_to_end(&mut buf)?;
    ensure!(buf.len() <= 1048576, "size");
    let v: V = serde_json::from_slice(&buf)?;
    ensure!(v["ok"] == true, "API");
    Ok(v)
}
pub fn export(c: &V) -> V {
    FIELDS
        .iter()
        .map(|f| (f.to_string(), c[*f].clone()))
        .collect()
}
fn hash(c: &V) -> String {
    hex::encode(Sha256::digest(c.to_string()))
}
pub fn sync() -> Result<()> {
    sync_with(request, crate::win::users)
}
pub fn sync_with(
    request: impl Fn(&V, &str, V) -> Result<V>,
    enumerate: impl Fn() -> Result<Vec<String>>,
) -> Result<()> {
    let s = read("remote_state.json")?;
    if s["enabled"] != true {
        return Ok(());
    }
    if s["registered"] != true {
        request(
            &s,
            "device-register",
            json!({"device_id":s["device_id"],"token":s["device_token"],"name":s["device_name"],"platform":"Windows"}),
        )?;
    }
    request(
        &s,
        "device-pair-code",
        json!({"code":code(&s,Local::now().timestamp())?}),
    )?;
    let c = config()?;
    let b = read("break_state.json")?;
    let settings = export(&c);
    let mut users = enumerate()?;
    users.truncate(64);
    let rows:Vec<_>=users.iter().map(|u|{
 let (state,seconds)=status(&c,&b,u,now());
 let label=match state{"work"|"grace"=>"allowed",other=>other};
 json!({"name":u,"controlled":selected(&c,u),"state":label,"seconds":seconds,"next_event":seconds.map(|_|if label=="allowed"{"lock"}else{"unlock"})})
 }).collect();
    let response = request(
        &s,
        "device-sync",
        json!({"config":settings,"local_dirty":hash(&settings)!=s["last_config_hash"],"known_revision":s["known_revision"],"available_users":users,"user_statuses":rows}),
    )?;
    locked("remote_state.lock", || {
        let mut fresh = read("remote_state.json")?;
        ensure!(fresh == s, "settings changed");
        let remote = &response["config"];
        validate(remote)?;
        ensure!(export(remote) == *remote, "unknown fields");
        let mut ack = vec![];
        if settings != *remote
            || response["commands"]
                .as_array()
                .is_some_and(|a| !a.is_empty())
        {
            change(|current| {
                ensure!(export(current) == settings, "concurrent change");
                for f in FIELDS {
                    current[f] = remote[f].clone()
                }
                for cmd in response["commands"].as_array().into_iter().flatten() {
                    let p = &cmd["payload"];
                    let u = p["username"].as_str().unwrap_or_default();
                    if cmd["type"] == "grant-time" && users.iter().any(|name| name == u) {
                        let id = cmd["id"]
                            .as_i64()
                            .or_else(|| cmd["id"].as_str()?.parse().ok())
                            .context("command")?;
                        grant(
                            current,
                            u,
                            p["minutes"].as_i64().context("minutes")?,
                            Some(&format!(
                                "{}:{id}",
                                s["device_id"].as_str().context("device")?
                            )),
                            now(),
                        )?;
                        ack.push(id);
                    }
                }
                Ok(())
            })?;
        }
        fresh["known_revision"] = response["revision"].clone();
        fresh["registered"] = json!(true);
        fresh["last_config_hash"] = json!(hash(remote));
        fresh["paired"] = response["paired"].clone();
        fresh["last_success"] = json!(Local::now().timestamp());
        fresh["last_error"] = json!("");
        write("remote_state.json", &fresh)?;
        Ok(ack)
    })
    .and_then(|ack| {
        if !ack.is_empty() {
            request(&s, "device-ack", json!({"command_ids":ack}))?;
        }
        Ok(())
    })
}
