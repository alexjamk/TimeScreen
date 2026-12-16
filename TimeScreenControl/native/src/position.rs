use super::*;
use std::{
    fs,
    path::{Path, PathBuf},
};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};
fn path() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("TimeScreen")
            .join("timer_state.json"),
    )
}
fn save_to(p: &Path, x: i32, y: i32) -> Result<()> {
    fs::create_dir_all(p.parent().context("profile")?)?;
    let tmp = p.with_extension(uuid::Uuid::new_v4().to_string());
    fs::write(&tmp, json!({"position":[x,y]}).to_string())?;
    fs::rename(tmp, p)?;
    Ok(())
}
fn load(p: &Path) -> Option<[i32; 2]> {
    let v: V = serde_json::from_slice(&fs::read(p).ok()?).ok()?;
    serde_json::from_value(v["position"].clone()).ok()
}
fn fit([x, y]: [i32; 2], r: RECT) -> [i32; 2] {
    [
        x.clamp(r.left, (r.right - 300).max(r.left)),
        y.clamp(r.top, (r.bottom - 50).max(r.top)),
    ]
}
pub unsafe fn place(h: HWND, dragged: bool) {
    let mut r = RECT::default();
    GetWindowRect(h, &mut r);
    let fallback = [GetSystemMetrics(0) - 326, 22];
    let pos = if dragged {
        [r.left, r.top]
    } else {
        path()
            .and_then(|p| load(&p))
            .or_else(|| {
                config()
                    .ok()
                    .and_then(|c| serde_json::from_value(c["timer_position"].clone()).ok())
            })
            .unwrap_or(fallback)
    };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as _,
        ..Default::default()
    };
    let mon = MonitorFromPoint(
        POINT {
            x: pos[0],
            y: pos[1],
        },
        MONITOR_DEFAULTTONEAREST,
    );
    let [x, y] = if GetMonitorInfoW(mon, &mut info) != 0 {
        fit(pos, info.rcWork)
    } else {
        fallback
    };
    SetWindowPos(h, HWND_TOPMOST, x, y, 300, 50, SWP_NOACTIVATE);
    if dragged {
        if let Some(p) = path() {
            let _ = save_to(&p, x, y);
        }
    }
}
#[test]
fn roundtrip() -> Result<()> {
    let p = dir().join("position.json");
    save_to(&p, -530, 180)?;
    assert_eq!(load(&p), Some([-530, 180]));
    let r = RECT {
        left: -1600,
        top: 0,
        right: 0,
        bottom: 900,
    };
    assert_eq!(fit([-530, 180], r), [-530, 180]);
    assert_eq!(fit([1000, 2200], r), [-300, 850]);
    fs::write(&p, "bad")?;
    assert!(load(&p).is_none());
    fs::remove_dir_all(dir())?;
    Ok(())
}
