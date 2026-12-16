use super::*;
use semver::Version;
use sha2::{Digest, Sha256};
use std::{fs, io::Read, path::PathBuf};
const LIMIT: u64 = 64 * 1024 * 1024;
const API: &str = "https://api.github.com/repos/alexjamk/TimeScreen/releases/latest";
pub const RELEASES: &str = "https://github.com/alexjamk/TimeScreen/releases";
#[derive(Clone, Debug)]
pub struct Package {
    pub version: Version,
    url: String,
    digest: String,
    size: u64,
}
fn parse(v: &V) -> Result<Option<Package>> {
    ensure!(
        v["draft"] == false && v["prerelease"] == false,
        "Нужен стабильный выпуск"
    );
    let tag = v["tag_name"].as_str().context("Нет версии")?;
    let version = Version::parse(tag.trim_start_matches('v'))?;
    if version <= Version::parse(env!("CARGO_PKG_VERSION"))? {
        return Ok(None);
    }
    ensure!(
        version.pre.is_empty() && version.build.is_empty(),
        "Неизвестный формат версии"
    );
    let name = format!("TimeScreenControl-Setup-{version}.exe");
    let url = format!("{RELEASES}/download/{tag}/{name}");
    let a = v["assets"]
        .as_array()
        .context("Нет файлов")?
        .iter()
        .find(|a| a["name"] == name && a["browser_download_url"] == url)
        .context("Не найден установщик Windows")?;
    let digest = a["digest"]
        .as_str()
        .and_then(|s| s.strip_prefix("sha256:"))
        .context("GitHub не предоставил SHA-256")?;
    let size = a["size"].as_u64().unwrap_or_default();
    ensure!(
        digest.len() == 64 && hex::decode(digest).is_ok() && (1..=LIMIT).contains(&size),
        "Недопустимый файл"
    );
    Ok(Some(Package {
        version,
        url,
        digest: digest.to_string(),
        size,
    }))
}
fn get(url: &str, max: u64) -> Result<Vec<u8>> {
    let agent = ureq::AgentBuilder::new()
        .user_agent(concat!("TimeScreen/", env!("CARGO_PKG_VERSION")))
        .redirects(0)
        .timeout(std::time::Duration::from_secs(60))
        .tls_connector(std::sync::Arc::new(native_tls::TlsConnector::new()?))
        .build();
    let mut location = url::Url::parse(url)?;
    for _ in 0..4 {
        ensure!(
            location.scheme() == "https"
                && matches!(
                    location.host_str(),
                    Some(
                        "api.github.com"
                            | "github.com"
                            | "objects.githubusercontent.com"
                            | "release-assets.githubusercontent.com"
                    )
                )
                && location.port().is_none(),
            "Ссылка за пределами GitHub"
        );
        let response = agent
            .get(location.as_str())
            .call()
            .map_err(|_| anyhow::anyhow!("GitHub недоступен. Повторите позже."))?;
        if matches!(response.status(), 301 | 302 | 303 | 307 | 308) {
            location = location.join(response.header("Location").context("Нет ссылки")?)?;
            continue;
        }
        ensure!(response.status() == 200, "Сбой загрузки");
        let mut bytes = vec![];
        response
            .into_reader()
            .take(max + 1)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= max, "Превышен размер файла");
        return Ok(bytes);
    }
    anyhow::bail!("Слишком много перенаправлений")
}
pub fn check() -> Result<Option<Package>> {
    let mut value: V = serde_json::from_slice(&get(API, 1024 * 1024)?)?;
    if let Some(tag) = value["tag_name"].as_str() {
        let trimmed = tag.trim_start_matches('v');
        if trimmed.matches('.').count() == 1 && trimmed.split('.').all(|n| n.parse::<u32>().is_ok())
        {
            value["tag_name"] = json!(format!("{tag}.0"));
        }
    }
    parse(&value)
}
impl Package {
    fn valid(&self, bytes: &[u8]) -> bool {
        bytes.len() as u64 == self.size && hex::encode(Sha256::digest(bytes)) == self.digest
    }
    fn path(&self) -> Result<PathBuf> {
        let app = std::env::current_exe()?;
        let root = app.parent().context("Нет папки приложения")?;
        ensure!(
            app.file_name()
                .unwrap_or_default()
                .eq_ignore_ascii_case("TimeScreenControl.exe"),
            "Обновление доступно после установки"
        );
        Ok(root.join(format!("Update-{}.exe", self.version)))
    }
    pub fn download(&self) -> Result<()> {
        use std::io::Write;
        let path = self.path()?;
        if path.exists() {
            ensure!(self.valid(&fs::read(path)?), "Повреждён загруженный файл");
            return Ok(());
        }
        let bytes = get(&self.url, self.size)?;
        ensure!(self.valid(&bytes), "Не совпала контрольная сумма");
        let tmp = path.with_extension(uuid::Uuid::new_v4().to_string());
        let mut f = fs::File::create_new(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(tmp, path)?;
        Ok(())
    }
    pub fn install(&self) -> Result<()> {
        let path = self.path()?;
        ensure!(self.valid(&fs::read(&path)?), "Файл изменился");
        std::process::Command::new(path).arg("/NORESTART").spawn()?;
        Ok(())
    }
}
#[test]
fn update_rules() -> Result<()> {
    let name = "TimeScreenControl-Setup-5.0.0.exe";
    let mut v = json!({"tag_name":"v5.0.0","draft":false,"prerelease":false,"assets":[{"name":name,"browser_download_url":format!("{RELEASES}/download/v5.0.0/{name}"),"size":3,"digest":format!("sha256:{}",hex::encode(Sha256::digest(b"abc")))}]});
    let p = parse(&v)?.unwrap();
    assert!(p.valid(b"abc"));
    assert!(!p.valid(b"abd"));
    v["assets"][0]["browser_download_url"] = json!("https://example.org");
    assert!(parse(&v).is_err());
    v["tag_name"] = json!("v3.10.0");
    assert!(parse(&v)?.is_none());
    v["prerelease"] = json!(true);
    assert!(parse(&v).is_err());
    Ok(())
}
