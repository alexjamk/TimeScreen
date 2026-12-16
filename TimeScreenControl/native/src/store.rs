use super::*;
use hmac::{Hmac, Mac};
use rand::RngCore;
use sha2::Sha256;
use std::fs;

pub fn mac(k: &[u8], msg: &[u8]) -> Vec<u8> {
    let mut h = Hmac::<Sha256>::new_from_slice(k).unwrap();
    h.update(msg);
    h.finalize().into_bytes().to_vec()
}
pub fn random() -> [u8; 32] {
    let mut b = [0; 32];
    rand::rngs::OsRng.fill_bytes(&mut b);
    b
}
pub fn defaults() -> V {
    json!({"enabled":false,"controlled_users":[],"intervals":[],"show_timer":true,"break_enabled":false,"work_duration_minutes":60,"break_duration_minutes":10,"grace_until_by_user":{},"password_hash":null,"timer_position":[100,100]})
}
pub fn decode(bytes: &[u8], k: &[u8]) -> Result<V> {
    ensure!(k.len() >= 32, "Ключ повреждён");
    let mut c: V = serde_json::from_slice(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes))?;
    let sig = c
        .as_object_mut()
        .context("config")?
        .remove("_hash")
        .context("Подпись отсутствует")?;
    let mut h = Hmac::<Sha256>::new_from_slice(k)?;
    h.update(&serde_json::to_vec(&c)?);
    h.verify_slice(&hex::decode(sig.as_str().context("hash")?)?)
        .map_err(|_| anyhow::anyhow!("Ошибка подписи настроек"))?;
    let mut result = defaults();
    result
        .as_object_mut()
        .unwrap()
        .extend(c.as_object().unwrap().clone());
    validate(&result)?;
    Ok(result)
}
pub fn config() -> Result<V> {
    let p = dir().join("pc_config.json");
    let k = dir().join("integrity.key");
    if !p.try_exists()? && !k.try_exists()? {
        return Ok(defaults());
    }
    decode(&fs::read(p)?, &fs::read(k)?)
}
pub fn read(name: &str) -> Result<V> {
    let path = dir().join(name);
    if !path.try_exists()? {
        return Ok(json!({}));
    }
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
pub fn write(name: &str, v: &V) -> Result<()> {
    use std::io::Write;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::*;
    let tmp = dir().join(format!("{}.tmp", uuid::Uuid::new_v4()));
    let mut f = fs::File::create_new(&tmp)?;
    if name == "remote_state.json" {
        use std::os::windows::process::CommandExt;
        let result = std::process::Command::new(r"C:\Windows\System32\icacls.exe")
            .arg(&tmp)
            .args([
                "/inheritance:r",
                "/grant:r",
                "*S-1-5-18:F",
                "*S-1-5-32-544:F",
                #[cfg(test)]
                "*S-1-3-4:F", // OWNER RIGHTS только для временных тестовых файлов
            ])
            .creation_flags(0x08000000)
            .output()?;
        ensure!(result.status.success(), "Ошибка защиты ключа устройства");
    }
    f.write_all(&serde_json::to_vec_pretty(v)?)?;
    f.sync_all()?;
    drop(f);
    let wide = |p: &std::path::Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    if unsafe {
        MoveFileExW(
            wide(&tmp).as_ptr(),
            wide(&dir().join(name)).as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        let e = std::io::Error::last_os_error();
        let _ = fs::remove_file(tmp);
        return Err(e.into());
    }
    Ok(())
}
pub fn locked<T>(name: &str, op: impl FnOnce() -> Result<T>) -> Result<T> {
    let f = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir().join(name))?;
    f.lock()?;
    op()
}
pub fn change(op: impl FnOnce(&mut V) -> Result<()>) -> Result<()> {
    locked("config.lock", || {
        let mut c = config()?;
        op(&mut c)?;
        validate(&c)?;
        let p = dir().join("integrity.key");
        if !p.try_exists()? {
            use std::io::Write;
            fs::File::create_new(&p)?.write_all(&random())?
        }
        let sig = hex::encode(mac(&fs::read(p)?, &serde_json::to_vec(&c)?));
        c["_hash"] = json!(sig);
        write("pc_config.json", &c)
    })
}
pub fn verify(p: &str, c: &V) -> bool {
    let Some(h) = c["password_hash"].as_str() else {
        return false;
    };
    if let Some(s) = h.strip_prefix("$sha256$") {
        use sha2::Digest;
        return s
            .split_once('$')
            .is_some_and(|(salt, d)| hex::encode(Sha256::digest(format!("{salt}{p}"))) == d);
    }
    !p.is_empty() && p.len() <= 72 && bcrypt::verify(p, h).unwrap_or(false)
}
