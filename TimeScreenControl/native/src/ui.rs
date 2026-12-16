use super::*;
use std::ptr::{null, null_mut};
use win::wide;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{
        LibraryLoader::GetModuleHandleW, RemoteDesktop::ProcessIdToSessionId, Services::*,
        Threading::GetCurrentThreadId,
    },
    UI::{Controls::*, WindowsAndMessaging::*},
};
const EVENT: u32 = WM_APP + 10;
#[test]
fn lock_cursors() -> Result<()> {
    unsafe {
        let w = Window::new(480, 360, NORMAL, 0)?;
        let original = GetCursor();
        let pointer = LoadCursorW(null_mut(), IDC_HAND);
        let arrow = LoadCursorW(null_mut(), IDC_ARROW);
        let beam = LoadCursorW(null_mut(), IDC_IBEAM);
        for id in [4, 5, 6, 7, 9, 10, 11, 12] {
            let child = w.item(
                id,
                if id == 4 { "EDIT" } else { "BUTTON" },
                "",
                0,
                0,
                120,
                40,
                if id == 4 {
                    ES_PASSWORD as u32
                } else {
                    BS_OWNERDRAW as u32
                },
            );
            ensure!(!child.is_null(), "control");
            for mode in [1, 4] {
                SetWindowLongW(w.0, GWL_USERDATA, mode);
                SetCursor(arrow);
                SendMessageW(
                    child,
                    WM_SETCURSOR,
                    child as _,
                    HTCLIENT as isize | ((WM_MOUSEMOVE as isize) << 16),
                );
                let actual = GetCursor();
                SetCursor(original);
                assert_eq!(
                    actual,
                    if id == 4 { beam } else { pointer },
                    "control {id} mode {mode}"
                );
            }
        }
        Ok(())
    }
}
pub fn message(s: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(s).as_ptr(),
            wide("TimeScreen").as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}
unsafe extern "system" fn handler(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        // Child controls pass WM_SETCURSOR to the parent before applying their class cursor.
        WM_SETCURSOR
            if matches!(GetWindowLongW(h, GWL_USERDATA), 1 | 4)
                && (l as u16) == HTCLIENT as u16
                && w as HWND != h
                && matches!(GetDlgCtrlID(w as HWND),4..=7|9..=12) =>
        {
            let icon = if GetDlgCtrlID(w as HWND) == 4 {
                IDC_IBEAM
            } else {
                IDC_HAND
            };
            SetCursor(LoadCursorW(null_mut(), icon));
            1
        }
        WM_CTLCOLOREDIT if matches!(GetWindowLongW(h, GWL_USERDATA), 1 | 4) => {
            SetTextColor(w as _, 0xffffff);
            SetBkColor(w as _, background::FIELD);
            SetDCBrushColor(w as _, background::FIELD);
            GetStockObject(DC_BRUSH) as _
        }
        WM_COMMAND
            if w & 0xffff == 4
                && matches!(w >> 16, 0x100 | 0x200)
                && matches!(GetWindowLongW(h, GWL_USERDATA), 1 | 4) =>
        {
            let mut r = RECT::default();
            GetWindowRect(l as _, &mut r);
            MapWindowPoints(null_mut(), h, &mut r as *mut RECT as _, 2);
            InflateRect(&mut r, 48, 13);
            InvalidateRect(h, &r, 1);
            InvalidateRect(l as _, null(), 1);
            0
        }
        WM_DRAWITEM if matches!(GetWindowLongW(h, GWL_USERDATA), 1 | 4) && l != 0 => {
            lock::button(&*(l as *const DRAWITEMSTRUCT));
            1
        }
        WM_ERASEBKGND
            if matches!(GetWindowLongW(h, GWL_USERDATA), 1 | 4) && background::paint(h, w as _) =>
        {
            background::field(h, w as _);
            1
        }
        WM_NCHITTEST if GetWindowLongW(h, GWL_USERDATA) == 2 => HTCAPTION as _,
        WM_EXITSIZEMOVE if GetWindowLongW(h, GWL_USERDATA) == 2 => {
            position::place(h, true);
            0
        }
        WM_DISPLAYCHANGE if GetWindowLongW(h, GWL_USERDATA) == 2 => {
            position::place(h, false);
            0
        }
        WM_DISPLAYCHANGE if GetWindowLongW(h, GWL_USERDATA) == 1 => {
            SetWindowPos(
                h,
                HWND_TOPMOST,
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
                SWP_NOACTIVATE,
            );
            background::reset();
            lock::layout(h);
            InvalidateRect(h, null(), 1);
            0
        }
        WM_CTLCOLORBTN => {
            SetTextColor(w as _, 0xFAEDE3);
            SetBkColor(w as _, 0x392416);
            GetClassLongPtrW(h, GCLP_HBRBACKGROUND) as _
        }
        WM_COMMAND if w >> 16 == 0 => {
            PostThreadMessageW(GetCurrentThreadId(), EVENT, w, l);
            0
        }
        WM_CLOSE => {
            if GetWindowLongW(h, GWL_STYLE) as u32 & WS_SYSMENU != 0 {
                PostQuitMessage(0)
            }
            0
        }
        WM_CTLCOLORSTATIC => {
            SetBkMode(w as _, TRANSPARENT as _);
            SetTextColor(w as _, 0xFAEDE3);
            GetStockObject(NULL_BRUSH) as _
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}
struct Window(HWND, HFONT, HFONT, HBRUSH);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
            DeleteObject(self.1);
            DeleteObject(self.2);
            DeleteObject(self.3);
        }
    }
}
impl Window {
    unsafe fn new(width: i32, height: i32, style: u32, ex: u32) -> Result<Self> {
        let name = wide("TimeScreen4");
        let instance = GetModuleHandleW(null());
        let brush = CreateSolidBrush(0x392416);
        let class = WNDCLASSW {
            lpfnWndProc: Some(handler),
            lpszClassName: name.as_ptr(),
            hInstance: instance,
            hIcon: LoadIconW(instance, 101usize as _),
            hbrBackground: brush,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        ensure!(RegisterClassW(&class) != 0, "class");
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        };
        AdjustWindowRectEx(&mut rect, style, 0, ex);
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        let handle = CreateWindowExW(
            ex,
            name.as_ptr(),
            wide("TimeScreen Control  •  4.0 beta").as_ptr(),
            style,
            (GetSystemMetrics(0) - w) / 2,
            ((GetSystemMetrics(1) - h) / 2).max(0),
            w,
            h,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        ensure!(!handle.is_null(), "window");
        let font = |size, bold| {
            CreateFontW(
                size,
                0,
                0,
                0,
                bold,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                wide("Segoe UI").as_ptr(),
            )
        };
        SetTimer(handle, 1, 500, None);
        Ok(Self(handle, font(-16, 400), font(-23, 600), brush))
    }
    #[allow(clippy::too_many_arguments)]
    unsafe fn item(
        &self,
        id: i32,
        class: &str,
        label: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        flags: u32,
    ) -> HWND {
        let control = CreateWindowExW(
            0,
            wide(class).as_ptr(),
            wide(label).as_ptr(),
            WS_CHILD | WS_VISIBLE | flags,
            x,
            y,
            w,
            h,
            self.0,
            id as _,
            GetModuleHandleW(null()),
            null(),
        );
        SendMessageW(
            control,
            WM_SETFONT,
            if id == 1 { self.2 } else { self.1 } as usize,
            1,
        );
        control
    }
    unsafe fn label(&self, id: i32, label: &str, x: i32, y: i32, w: i32) {
        self.item(id, "STATIC", label, x, y, w, 30, 0);
    }
    unsafe fn button(&self, id: i32, label: &str, x: i32, y: i32, w: i32) {
        self.item(id, "BUTTON", label, x, y, w, 35, WS_TABSTOP);
    }
    unsafe fn edit(&self, id: i32, label: &str, x: i32, y: i32, w: i32, mask: bool) {
        self.item(
            id,
            "EDIT",
            label,
            x,
            y,
            w,
            28,
            WS_TABSTOP
                | WS_BORDER
                | ES_AUTOHSCROLL as u32
                | if mask { ES_PASSWORD as u32 } else { 0 },
        );
    }
    unsafe fn check(&self, id: i32, label: &str, x: i32, y: i32, on: bool) {
        self.item(
            id,
            "BUTTON",
            label,
            x,
            y,
            168,
            26,
            WS_TABSTOP | BS_AUTOCHECKBOX as u32,
        );
        CheckDlgButton(self.0, id, on as u32);
    }
    unsafe fn checked(&self, id: i32) -> bool {
        IsDlgButtonChecked(self.0, id) == 1
    }
    unsafe fn text(&self, id: i32) -> String {
        let h = GetDlgItem(self.0, id);
        let mut b = vec![0; GetWindowTextLengthW(h) as usize + 1];
        let n = GetWindowTextW(h, b.as_mut_ptr(), b.len() as i32);
        String::from_utf16_lossy(&b[..n as usize])
    }
    unsafe fn set(&self, id: i32, s: &str) {
        if self.text(id) != s {
            let h = GetDlgItem(self.0, id);
            let mut r = RECT::default();
            GetWindowRect(h, &mut r);
            MapWindowPoints(null_mut(), self.0, &mut r as *mut RECT as _, 2);
            InvalidateRect(self.0, &r, 1);
            SetWindowTextW(h, wide(s).as_ptr());
        }
    }
    unsafe fn event(&self) -> Option<i32> {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            match msg.message {
                EVENT => return Some(msg.wParam as i32),
                WM_TIMER => return Some(0),
                WM_KEYDOWN if msg.wParam == 13 && GetDlgCtrlID(msg.hwnd) == 4 => return Some(5),
                _ => {
                    if IsDialogMessageW(self.0, &msg) == 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
        }
        None
    }
}
const NORMAL: u32 = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
pub fn intervals(s: &str) -> Result<V> {
    let mut a = vec![];
    for line in s.lines().map(str::trim).filter(|s| !s.is_empty()) {
        let mut parts = line.split_whitespace();
        let (start, end) = parts
            .next()
            .unwrap()
            .split_once('-')
            .context("Укажите интервал через дефис")?;
        let mut days = vec![];
        for d in parts.next().unwrap_or("1234567").bytes() {
            ensure!((b'1'..=b'7').contains(&d), "Дни недели от 1 до 7");
            days.push(d - b'1')
        }
        ensure!(parts.next().is_none(), "Один интервал в строке");
        a.push(json!({"start":start,"end":end,"days":days}));
    }
    Ok(json!(a))
}
fn render(c: &V) -> String {
    c["intervals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            format!(
                "{}-{} {}",
                i["start"].as_str().unwrap(),
                i["end"].as_str().unwrap(),
                i["days"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|d| (d.as_u64().unwrap() + 1).to_string())
                    .collect::<String>()
            )
        })
        .collect::<Vec<_>>()
        .join("\r\n")
}
pub fn settings() -> Result<()> {
    unsafe {
        let mut c = config()?;
        let users = win::users()?;
        let w = Window::new(560, 550, NORMAL, 0)?;
        w.label(1, "Семейное время", 22, 12, 210);
        w.button(26, "Фон", 240, 10, 64);
        w.button(27, "Сброс", 310, 10, 72);
        w.button(20, "О программе", 390, 10, 148);
        w.check(2, "Включить защиту", 22, 55, c["enabled"] == true);
        w.check(3, "Таймер", 206, 55, c["show_timer"] == true);
        w.check(7, "Перерывы", 390, 55, c["break_enabled"] == true);
        w.label(8, "Учётные записи Windows  •  выберите мышью", 22, 90, 515);
        let list = w.item(
            9,
            "LISTBOX",
            "",
            22,
            116,
            516,
            72,
            WS_TABSTOP
                | WS_BORDER
                | WS_VSCROLL
                | LBS_MULTIPLESEL as u32
                | LBS_NOINTEGRALHEIGHT as u32,
        );
        for (i, u) in users.iter().enumerate() {
            SendMessageW(list, LB_ADDSTRING, 0, wide(u).as_ptr() as _);
            if c["controlled_users"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| key(v.as_str().unwrap()) == key(u))
            {
                SendMessageW(list, LB_SETSEL, 1, i as _);
            }
        }
        w.label(
            10,
            "Разрешённые часы   •   08:00-21:00 12345   (1 — Пн, 7 — Вс)",
            22,
            200,
            516,
        );
        w.item(
            11,
            "EDIT",
            &render(&c),
            22,
            225,
            516,
            78,
            WS_TABSTOP
                | WS_BORDER
                | WS_VSCROLL
                | (ES_MULTILINE | ES_WANTRETURN | ES_AUTOVSCROLL) as u32,
        );
        w.label(12, "Перерыв, мин", 22, 320, 130);
        w.edit(
            13,
            &c["break_duration_minutes"].to_string(),
            156,
            316,
            68,
            false,
        );
        w.label(14, "После работы, мин", 260, 320, 160);
        w.edit(
            15,
            &c["work_duration_minutes"].to_string(),
            440,
            316,
            98,
            false,
        );
        w.label(16, "Новый пароль  •  от 4 символов", 22, 358, 255);
        w.edit(17, "", 22, 383, 245, true);
        w.label(18, "Повторите пароль", 296, 358, 240);
        w.edit(19, "", 296, 383, 242, true);
        w.button(21, "Связать с сайтом", 22, 429, 173);
        w.button(22, "Отключить", 205, 429, 120);
        w.label(23, "", 336, 436, 200);
        w.label(24, "", 22, 498, 359);
        w.button(25, "Сохранить", 390, 490, 148);
        ShowWindow(w.0, SW_SHOW);
        while let Some(event) = w.event() {
            let act = || -> Result<()> {
                match event {
                    0 => {
                        let s = read("remote_state.json")?;
                        let t = Local::now().timestamp();
                        let label = if s["enabled"] != true {
                            "Связь выключена".to_string()
                        } else if s["paired"] == true {
                            "Устройство связано".to_string()
                        } else if s["registered"] != true
                            || t - s["last_success"].as_i64().unwrap_or(0) > 60
                        {
                            "Ожидаем сервер…".to_string()
                        } else {
                            format!("Код {}  ·  {} с", remote::code(&s, t)?, 60 - t % 60)
                        };
                        w.set(23, &label);
                    }
                    20 => {
                        let question=wide("TimeScreen Control 4.0 beta\nAlex  ·  k-alex.ru\n\nОткрыть выпуски на GitHub?");
                        if MessageBoxW(
                            w.0,
                            question.as_ptr(),
                            wide("О программе").as_ptr(),
                            MB_YESNO,
                        ) == IDYES
                        {
                            windows_sys::Win32::UI::Shell::ShellExecuteW(
                                w.0,
                                null(),
                                wide("https://github.com/alexjamk/TimeScreen/releases").as_ptr(),
                                null(),
                                null(),
                                1,
                            );
                        }
                    }
                    26 => background::choose(w.0)?,
                    27 => {
                        let p = dir().join("lock_background.jpg");
                        if p.try_exists()? {
                            std::fs::remove_file(p)?
                        }
                    }
                    21 | 22 => remote::enable(
                        &std::env::var("COMPUTERNAME").unwrap_or("PC".into()),
                        event == 21,
                    )?,
                    25 => {
                        let mut next = c.clone();
                        let selected_users: Vec<_> = users
                            .iter()
                            .enumerate()
                            .filter(|(i, _)| SendMessageW(list, LB_GETSEL, *i, 0) > 0)
                            .map(|(_, u)| u)
                            .collect();
                        next["controlled_users"] = json!(selected_users);
                        next["intervals"] = intervals(&w.text(11))?;
                        for (id, f) in [(2, "enabled"), (3, "show_timer"), (7, "break_enabled")] {
                            next[f] = json!(w.checked(id))
                        }
                        for (id, f) in [
                            (13, "break_duration_minutes"),
                            (15, "work_duration_minutes"),
                        ] {
                            next[f] = json!(w.text(id).parse::<u32>()?)
                        }
                        validate(&next)?;
                        let p = w.text(17);
                        ensure!(p == w.text(19), "Пароли различаются");
                        if !p.is_empty() || c["password_hash"].is_null() {
                            ensure!(
                                p.chars().count() >= 4 && p.len() <= 72,
                                "Минимум 4 символа, максимум 72 байта"
                            );
                            next["password_hash"] = json!(bcrypt::hash(p, 12)?)
                        }
                        if selected(&next,&win::current()?) && MessageBoxW(w.0,wide("Вы выбрали текущий сеанс. Он может быть сразу заблокирован. Применить настройки?").as_ptr(),wide("TimeScreen").as_ptr(),MB_YESNO|MB_DEFBUTTON2)!=IDYES{
                            anyhow::bail!("Изменения отменены")
                        }
                        change(|v| {
                            ensure!(
                                remote::export(v) == remote::export(&c)
                                    && v["password_hash"] == c["password_hash"],
                                "Настройки изменились. Откройте окно заново"
                            );
                            for f in FIELDS.into_iter().chain(["password_hash"]) {
                                v[f] = next[f].clone()
                            }
                            Ok(())
                        })?;
                        w.set(17, "");
                        w.set(19, "");
                        w.set(
                            24,
                            &format!("Сохранено в {}", Local::now().format("%H:%M:%S")),
                        );
                    }
                    _ => {}
                }
                Ok(())
            };
            if let Err(e) = act() {
                w.set(24, &e.to_string())
            } else if event == 25 {
                c = config()?
            }
        }
        Ok(())
    }
}
unsafe fn service_alive(pid: u32) -> bool {
    let mgr = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
    if mgr.is_null() {
        return false;
    }
    let svc = OpenServiceW(
        mgr,
        wide("TimeScreenControl").as_ptr(),
        SERVICE_QUERY_STATUS,
    );
    CloseServiceHandle(mgr);
    if svc.is_null() {
        return false;
    }
    let mut s = SERVICE_STATUS_PROCESS::default();
    let mut size = 0;
    let ok = QueryServiceStatusEx(
        svc,
        SC_STATUS_PROCESS_INFO,
        &mut s as *mut _ as _,
        std::mem::size_of_val(&s) as _,
        &mut size,
    );
    CloseServiceHandle(svc);
    ok != 0 && s.dwProcessId == pid && s.dwCurrentState == SERVICE_RUNNING
}
pub fn preview() -> Result<()> {
    agent(0)
}
pub fn agent(pid: u32) -> Result<()> {
    unsafe {
        let demo = pid == 0;
        let _graphics = lock::Graphics::start();
        let mut id = 0;
        ProcessIdToSessionId(std::process::id(), &mut id);
        let u = if demo {
            "Пример".into()
        } else {
            win::current()?
        };
        let w = Window::new(
            980.min((GetSystemMetrics(0) - 60).max(800)),
            570.min((GetSystemMetrics(1) - 90).max(470)),
            if demo { NORMAL } else { WS_POPUP },
            if demo {
                0
            } else {
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED
            },
        )?;
        struct Countdown(HFONT);
        impl Drop for Countdown {
            fn drop(&mut self) {
                unsafe {
                    DeleteObject(self.0);
                }
            }
        }
        let digits = Countdown(lock::font(46, 600, "Segoe UI"));
        let mut mode = 0;
        let mut event = 0;
        let mut last = None;
        let mut warning = None;
        loop {
            let (state, seconds, show) = if demo {
                ("blocked", Some(3600), true)
            } else {
                if !service_alive(pid) || win::active() != id {
                    return Ok(());
                }
                let c = config()?;
                if !selected(&c, &u) {
                    return Ok(());
                }
                let (s, t) = status(&c, &read("break_state.json")?, &u, now());
                (s, t, c["show_timer"] == true)
            };
            let n = seconds.unwrap_or(0);
            let locked = matches!(state, "blocked" | "break");
            if state == "work"
                && [600, 300, 60]
                    .into_iter()
                    .any(|m| n <= m && last.is_some_and(|v| v > m))
            {
                warning = Some(std::time::Instant::now())
            }
            last = Some(n);
            let alert = state == "work" && warning.is_some_and(|t| t.elapsed().as_secs() < 7);
            let target = if locked {
                1
            } else if (show && seconds.is_some()) || alert {
                2
            } else {
                3
            };
            if mode != target {
                ShowWindow(w.0, SW_HIDE);
                while !GetWindow(w.0, GW_CHILD).is_null() {
                    DestroyWindow(GetWindow(w.0, GW_CHILD));
                }
                background::reset();
                mode = target;
                SetWindowLongW(w.0, GWL_USERDATA, if demo { 4 } else { mode });
                InvalidateRect(w.0, null(), 1);
                if locked {
                    if !demo {
                        let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
                        let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
                        SetLayeredWindowAttributes(w.0, 0, 255, LWA_ALPHA);
                        SetWindowPos(
                            w.0,
                            HWND_TOPMOST,
                            left,
                            top,
                            GetSystemMetrics(SM_CXVIRTUALSCREEN),
                            GetSystemMetrics(SM_CYVIRTUALSCREEN),
                            0,
                        );
                    }
                    for (id, label) in [
                        (1, String::new()),
                        (2, format!("TimeScreen    /    {u}")),
                        (3, "Пароль родителя".into()),
                        (
                            8,
                            if demo {
                                "Предпросмотр · действия отключены".into()
                            } else {
                                "Если нет списка пользователей, нажмите «Отключить сеанс»".into()
                            },
                        ),
                    ] {
                        let child = w.item(
                            id,
                            "STATIC",
                            &label,
                            0,
                            0,
                            1,
                            1,
                            0x0001 | 0x0080, // SS_CENTER | SS_NOPREFIX
                        );
                        if id == 1 {
                            SendMessageW(child, WM_SETFONT, digits.0 as _, 0);
                        }
                    }
                    let field = w.item(
                        4,
                        "EDIT",
                        "",
                        0,
                        0,
                        1,
                        1,
                        WS_TABSTOP | (ES_CENTER | ES_PASSWORD | ES_AUTOHSCROLL) as u32,
                    );
                    SendMessageW(field, WM_SETFONT, w.2 as _, 0);
                    for id in [5, 6, 7, 12, 9, 10, 11] {
                        w.item(
                            id,
                            "BUTTON",
                            lock::info(id).0,
                            0,
                            0,
                            1,
                            1,
                            WS_TABSTOP | BS_OWNERDRAW as u32,
                        );
                    }
                    lock::layout(w.0);
                    ShowWindow(w.0, SW_SHOW);
                    SetForegroundWindow(w.0);
                    windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(GetDlgItem(w.0, 4));
                } else if mode == 2 {
                    SetLayeredWindowAttributes(w.0, 0, 224, LWA_ALPHA);
                    position::place(w.0, false);
                    w.label(2, "", 14, 14, 280);
                    ShowWindow(w.0, SW_SHOWNOACTIVATE);
                }
            }
            let count = format!("{:02}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60);
            if locked {
                w.set(1, &count);
                w.set(
                    2,
                    &format!(
                        "{}   ·   {u}",
                        if state == "break" {
                            "Перерыв завершится через"
                        } else {
                            "Доступ через"
                        }
                    ),
                );
                if !demo {
                    SetWindowPos(
                        w.0,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                    let r = match event {
                        5 => {
                            let p = w.text(4);
                            w.set(4, "");
                            if p.is_empty() {
                                Err(anyhow::anyhow!("Введите пароль"))
                            } else {
                                win::unlock(pid, &p)
                            }
                        }
                        6 => win::elevate("--grant"),
                        7 | 12 => {
                            w.set(4, "");
                            w.set(8, lock::info(event).1);
                            UpdateWindow(w.0);
                            UpdateWindow(GetDlgItem(w.0, 8));
                            let result = if event == 7
                                && windows_sys::Win32::System::Shutdown::LockWorkStation() != 0
                            {
                                Ok(())
                            } else {
                                win::switch()
                            };
                            w.set(
                                8,
                                "Если нет списка пользователей, нажмите «Отключить сеанс»",
                            );
                            result
                        }
                        9..=11 => power(w.0, event),
                        _ => Ok(()),
                    };
                    if let Err(e) = r {
                        w.set(8, &e.to_string())
                    }
                }
            } else if mode == 2 {
                w.set(
                    2,
                    &format!(
                        "{}   ·   {count}",
                        match state {
                            "work" if alert => "Скоро перерыв",
                            "work" => "До перерыва",
                            "grace" => "Доп. время",
                            _ => "До блокировки",
                        }
                    ),
                )
            }
            let Some(e) = w.event() else { return Ok(()) };
            event = e;
        }
    }
}
unsafe fn power(h: HWND, event: i32) -> Result<()> {
    use std::os::windows::process::CommandExt;
    let prompt = match event {
        9 => "Перейти в спящий режим?",
        10 => "Перезапустить компьютер?",
        _ => "Выключить компьютер?",
    };
    if MessageBoxW(
        h,
        wide(prompt).as_ptr(),
        wide("TimeScreen").as_ptr(),
        MB_YESNO | MB_DEFBUTTON2 | MB_TOPMOST,
    ) != IDYES
    {
        return Ok(());
    }
    if event == 9 {
        ensure!(
            windows_sys::Win32::System::Power::SetSuspendState(false, false, false),
            "Сон недоступен"
        )
    } else {
        ensure!(
            std::process::Command::new(r"C:\Windows\System32\shutdown.exe")
                .args([if event == 10 { "/r" } else { "/s" }, "/t", "0"])
                .creation_flags(0x08000000)
                .status()?
                .success(),
            "Действие недоступно"
        )
    }
    Ok(())
}
