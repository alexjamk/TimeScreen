use super::*;
use chrono::{Datelike, Timelike};
pub const FIELDS: [&str; 7] = [
    "enabled",
    "show_timer",
    "controlled_users",
    "intervals",
    "break_enabled",
    "break_duration_minutes",
    "work_duration_minutes",
];
pub fn key(s: &str) -> String {
    s.trim()
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .to_lowercase()
}
pub fn selected(c: &V, u: &str) -> bool {
    c["enabled"] == true
        && !key(u).is_empty()
        && c["controlled_users"]
            .as_array()
            .is_some_and(|a| a.iter().any(|v| key(v.as_str().unwrap_or("")) == key(u)))
}
pub fn validate(c: &V) -> Result<()> {
    for f in ["enabled", "show_timer", "break_enabled"] {
        ensure!(c[f].is_boolean(), "{f}")
    }
    for (f, n) in [
        ("break_duration_minutes", 180),
        ("work_duration_minutes", 1440),
    ] {
        ensure!((1..=n).contains(&c[f].as_i64().unwrap_or(0)), "{f}")
    }
    if let Some(g) = c.get("grace_until_by_user") {
        ensure!(g.is_object(), "grace")
    }
    let users = c["controlled_users"].as_array().context("users")?;
    ensure!(
        users.len() <= 32
            && users
                .iter()
                .all(|u| u.as_str().is_some_and(|s| !key(s).is_empty())),
        "users"
    );
    let a = c["intervals"].as_array().context("intervals")?;
    ensure!(a.len() <= 100, "intervals");
    for i in a {
        let days = i["days"].as_array().context("days")?;
        ensure!(
            !days.is_empty() && days.iter().all(|d| d.as_u64().is_some_and(|n| n < 7)),
            "days"
        );
        ensure!(i["start"] != i["end"], "Одинаковое время");
        for f in ["start", "end"] {
            let s = i[f].as_str().context("time")?;
            ensure!(
                s.len() == 5
                    && s.as_bytes()[2] == b':'
                    && s.bytes().filter(u8::is_ascii_digit).count() == 4
                    && chrono::NaiveTime::parse_from_str(s, "%H:%M").is_ok(),
                "Нужно ЧЧ:ММ"
            );
        }
    }
    Ok(())
}
pub fn grace(c: &V, u: &str, t: Time) -> i64 {
    let x = &c["grace_until_by_user"][key(u)];
    remaining(if x.is_null() { &c["grace_until"] } else { x }, t)
}
pub fn remaining(v: &V, t: Time) -> i64 {
    v.as_str()
        .and_then(|s| s.parse::<Time>().ok())
        .map_or(0, |x| (x - t).num_seconds().max(0))
}
pub fn grant(c: &mut V, u: &str, m: i64, id: Option<&str>, t: Time) -> Result<()> {
    ensure!(!key(u).is_empty() && (1..=180).contains(&m), "grant");
    if let Some(id) = id {
        let receipts = &mut c["grant_receipts"];
        if receipts.is_null() {
            *receipts = json!({})
        }
        let map = receipts.as_object_mut().context("receipts")?;
        map.retain(|_, v| v.as_f64().unwrap_or_default() > Local::now().timestamp() as f64);
        if map.contains_key(id) {
            return Ok(());
        }
        map.insert(id.into(), json!(Local::now().timestamp() + 86400));
    }
    let until = t + Duration::seconds(grace(c, u, t) + 60 * m);
    c["grace_until_by_user"][key(u)] = json!(until.format("%Y-%m-%dT%H:%M:%S%.6f").to_string());
    Ok(())
}
fn minute(v: &V) -> i64 {
    let s = v.as_str().unwrap();
    s[..2].parse::<i64>().unwrap() * 60 + s[3..].parse::<i64>().unwrap()
}
pub fn schedule(c: &V, t: Time) -> (bool, Option<i64>) {
    let a = c["intervals"].as_array().unwrap();
    if a.is_empty() {
        return (true, None);
    }
    let sec = t.num_seconds_from_midnight() as i64;
    let mut spans = Vec::new();
    for i in a {
        let start = minute(&i["start"]);
        let end = minute(&i["end"]);
        for day in i["days"].as_array().unwrap() {
            let offset =
                (day.as_i64().unwrap() - t.weekday().num_days_from_monday() as i64).rem_euclid(7);
            for d in [offset - 7, offset, offset + 7] {
                let base = d * 86400 - sec;
                spans.push((
                    base + start * 60,
                    base + end * 60 + if end < start { 86400 } else { 0 },
                ));
            }
        }
    }
    spans.sort_unstable();
    let mut end = 0;
    for (l, r) in spans {
        if r <= 0 {
            continue;
        }
        if l > end {
            return if end == 0 {
                (false, Some(l))
            } else {
                (true, Some(end))
            };
        }
        end = end.max(r);
        if end >= 604800 {
            return (true, None);
        }
    }
    (end > 0, (end > 0).then_some(end))
}
pub fn status(c: &V, b: &V, u: &str, t: Time) -> (&'static str, Option<i64>) {
    if !selected(c, u) {
        return (
            if c["enabled"] == true {
                "uncontrolled"
            } else {
                "disabled"
            },
            None,
        );
    }
    let g = grace(c, u, t);
    if g > 0 {
        return ("grace", Some(g));
    }
    let (allowed, next) = schedule(c, t);
    if !allowed {
        return ("blocked", next);
    }
    if c["break_enabled"] == true {
        let state = &b["users"][key(u)];
        let rest = remaining(&state["break_until"], t);
        if rest > 0 {
            return ("break", Some(rest));
        }
        let work = c["work_duration_minutes"].as_i64().unwrap() * 60
            - state["work_seconds"].as_f64().unwrap_or_default() as i64;
        if work < next.unwrap_or(i64::MAX) {
            return ("work", Some(work.max(0)));
        }
    }
    ("allowed", next)
}
pub fn tick(c: &V, b: &mut V, u: &str, t: Time, elapsed: i64) -> Option<i64> {
    let policy = json!({"enabled":c["enabled"]==true&&c["break_enabled"]==true,"work_minutes":c["work_duration_minutes"],"break_minutes":c["break_duration_minutes"]});
    if b["policy"] != policy {
        *b = json!({"policy":policy,"users":{},"version":1});
        return None;
    }
    if policy["enabled"] != true || !selected(c, u) || grace(c, u, t) > 0 || !schedule(c, t).0 {
        return None;
    }
    let s = &mut b["users"][key(u)];
    if remaining(&s["break_until"], t) > 0 {
        return None;
    }
    if !s["break_until"].is_null() {
        *s = json!({});
        return None;
    }
    if !(1..=15).contains(&elapsed) {
        return None;
    }
    let before = policy["work_minutes"].as_i64()? * 60
        - s["work_seconds"].as_f64().unwrap_or_default() as i64;
    if before <= elapsed {
        *s = json!({"work_seconds":0,"break_until":(t+Duration::minutes(policy["break_minutes"].as_i64()?)).format("%Y-%m-%dT%H:%M:%S").to_string()});
        return None;
    }
    s["work_seconds"] = json!(s["work_seconds"].as_f64().unwrap_or_default() as i64 + elapsed);
    [10, 5, 1]
        .into_iter()
        .find(|m| before > m * 60 && before - elapsed <= m * 60)
}
