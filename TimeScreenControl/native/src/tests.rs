use super::*;
#[test]
fn lost_ack() -> Result<()> {
    std::fs::create_dir(dir())?;
    change(|c| {
        *c = fixture();
        Ok(())
    })?;
    remote::enable("test", true)?;
    let response = |_: &V, action: &str, p: V| -> Result<V> {
        match action {
            "device-register" | "device-pair-code" => Ok(json!({"ok":true})),
            "device-sync" => {
                assert!(p["config"].get("password_hash").is_none());
                Ok(
                    json!({"config":p["config"],"revision":1,"paired":true,"commands":[{"type":"grant-time","id":"19","payload":{"username":"Настя","minutes":10}}]}),
                )
            }
            "device-ack" => {
                assert_eq!(p["command_ids"], json!([19]));
                anyhow::bail!("lost ack")
            }
            _ => panic!(),
        }
    };
    for _ in 0..2 {
        assert_eq!(
            remote::sync_with(response, || Ok(vec!["Настя".into()]))
                .unwrap_err()
                .to_string(),
            "lost ack"
        )
    }
    assert!((590..=600).contains(&grace(&config()?, "Настя", now())));
    std::fs::remove_dir_all(dir())?;
    Ok(())
}
thread_local! {pub static ROOT:std::path::PathBuf=std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());}
fn t() -> Time {
    "2026-12-14T08:00:00".parse().unwrap()
}
fn fixture() -> V {
    let mut c = defaults();
    c["enabled"] = json!(true);
    c["controlled_users"] = json!(["Настя"]);
    c["intervals"] = ui::intervals("08:00-21:00 12345").unwrap();
    c
}
#[test]
fn selected_only() {
    let mut c = fixture();
    assert_eq!(
        status(&c, &V::Null, "PC\\НАСТЯ", t() - Duration::seconds(1)),
        ("blocked", Some(1))
    );
    for u in ["", "Admin", "Настя2"] {
        assert_eq!(status(&c, &V::Null, u, t()), ("uncontrolled", None))
    }
    c["controlled_users"] = json!([]);
    assert!(!selected(&c, "Настя"));
    c["enabled"] = json!(false);
    assert_eq!(status(&c, &V::Null, "Настя", t()).0, "disabled")
}
#[test]
fn weekly() {
    let mut c = fixture();
    assert_eq!(schedule(&c, t()), (true, Some(46800)));
    assert_eq!(
        schedule(&c, t() + Duration::hours(13)),
        (false, Some(39600))
    );
    c["intervals"] = ui::intervals("23:00-09:00 7\n09:00-11:00 1\n10:00-14:00 1").unwrap();
    assert_eq!(schedule(&c, t()), (true, Some(21600)));
    c["intervals"] = ui::intervals("00:00-12:00\n12:00-00:00").unwrap();
    assert_eq!(schedule(&c, t()), (true, None));
    assert_eq!(schedule(&defaults(), t()), (true, None))
}
#[test]
fn malformed() {
    for s in [
        "12:00-12:00",
        "24:00-02:00",
        "12:00-13:00 8",
        "--",
        " 1:02-12:00",
        "12:60-13:00",
    ] {
        let mut c = fixture();
        assert!(
            ui::intervals(s)
                .and_then(|v| {
                    c["intervals"] = v;
                    validate(&c)
                })
                .is_err(),
            "{s}"
        )
    }
}
#[test]
fn breaks() {
    let mut c = fixture();
    c["break_enabled"] = json!(true);
    let mut b = json!({});
    let mut alerts = vec![];
    for i in 0..=360 {
        if let Some(n) = tick(&c, &mut b, "Настя", t() + Duration::seconds(i * 10), 10) {
            alerts.push(n)
        }
    }
    assert_eq!(alerts, [10, 5, 1]);
    let start = t() + Duration::hours(1);
    assert_eq!(status(&c, &b, "Настя", start), ("break", Some(600)));
    assert_eq!(status(&c, &b, "Admin", start).0, "uncontrolled");
    tick(&c, &mut b, "Настя", start + Duration::minutes(10), 10);
    assert_eq!(
        status(&c, &b, "Настя", start + Duration::minutes(10)),
        ("work", Some(3600))
    );
}
#[test]
fn grants() {
    let mut c = fixture();
    for k in ["a", "a", "b"] {
        grant(&mut c, "Настя", 10, Some(k), t()).unwrap()
    }
    assert_eq!(grace(&c, "НАСТЯ", t()), 1200);
    assert_eq!(grace(&c, "Admin", t()), 0);
    assert_eq!(grace(&c, "Настя", t() + Duration::minutes(20)), 0);
    assert!(grant(&mut c, "Admin", 181, None, t()).is_err())
}
#[test]
fn no_secrets() {
    let mut c = fixture();
    c["password_hash"] = json!("private");
    let e = remote::export(&c);
    assert!(e.get("password_hash").is_none());
    assert_eq!(e.as_object().unwrap().len(), 7);
}
#[test]
fn signed_storage() -> Result<()> {
    std::fs::create_dir(dir())?;
    change(|c| {
        *c = fixture();
        Ok(())
    })?;
    assert_eq!(config()?, fixture());
    let mut c = read("pc_config.json")?;
    c["enabled"] = json!(false);
    write("pc_config.json", &c)?;
    assert!(config().is_err());
    std::fs::remove_dir_all(dir())?;
    Ok(())
}
#[test]
fn legacy() -> Result<()> {
    std::fs::create_dir(dir())?;
    let script = r#"
import sys,json,secrets,pathlib,hmac,hashlib
sys.path.insert(0,'../src')
from config.security import compute_hash,hash_password
from config.manager import ConfigManager
p=pathlib.Path(sys.argv[1])
k=secrets.token_bytes(32)
c=dict(ConfigManager.DEFAULT_CONFIG,controlled_users=['\u041d\u0430\u0441\u0442\u044f'],password_hash=hash_password(sys.stdin.readline().strip()),grant_receipts={'test':1785239874.123456})
c['_hash']=compute_hash(c,k)
(p/'integrity.key').write_bytes(k)
(p/'pc_config.json').write_text(json.dumps(c),encoding='utf8')
print(int.from_bytes(hmac.digest(k,(123).to_bytes(8,'big'),'sha256')[-4:],'big')%1000000)
"#;
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let mut proc = Command::new("python")
        .args(["-c", script])
        .arg(dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let password = hex::encode(random());
    writeln!(proc.stdin.take().unwrap(), "{password}")?;
    let out = proc.wait_with_output()?;
    ensure!(out.status.success(), "Python fixture");
    let c = config()?;
    assert!(verify(&password, &c));
    assert!(!verify("", &c));
    assert_eq!(c["controlled_users"][0], "Настя");
    let k = std::fs::read(dir().join("integrity.key"))?;
    assert_eq!(
        remote::code(&json!({"pairing_secret":hex::encode(k)}), 123 * 60)?.parse::<u32>()?,
        String::from_utf8(out.stdout)?.trim().parse::<u32>()?
    );
    change(|c| grant(c, "Настя", 10, Some("x"), t()))?;
    assert!(Command::new("python")
        .args([
            "-c",
            r#"
import sys,json,pathlib
sys.path.insert(0,'../src')
from config.security import compute_hash
p=pathlib.Path(sys.argv[1])
c=json.loads((p/'pc_config.json').read_bytes())
assert compute_hash(c,(p/'integrity.key').read_bytes())==c['_hash']
"#
        ])
        .arg(dir())
        .status()?
        .success());
    std::fs::remove_dir_all(dir())?;
    Ok(())
}
