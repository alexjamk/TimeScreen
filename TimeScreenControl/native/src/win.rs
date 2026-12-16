use super::*;
use std::{
    io::{Read, Write},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    ptr::{null, null_mut},
    time::{Duration as Wait, Instant},
};
use windows_service::{
    service::*,
    service_control_handler::{self, ServiceControlHandlerResult as Reply},
};
use windows_sys::Win32::{
    Foundation::*,
    NetworkManagement::NetManagement::*,
    Security::*,
    Storage::FileSystem::*,
    System::{Environment::*, Pipes::*, RemoteDesktop::*, Threading::*},
    UI::Shell::*,
};
const NAME: &str = "TimeScreenControl";
const PIPE: &str = r"\\.\pipe\TimeScreenControl4";
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn string(p: *const u16) -> String {
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
}
pub fn admin() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}
pub fn elevate(arg: &str) -> Result<()> {
    let path = std::env::current_exe()?;
    ensure!(
        unsafe {
            ShellExecuteW(
                null_mut(),
                wide("runas").as_ptr(),
                wide(&path.to_string_lossy()).as_ptr(),
                wide(arg).as_ptr(),
                null(),
                1,
            )
        } as usize
            > 32,
        "Запуск отменён"
    );
    Ok(())
}
pub fn users() -> Result<Vec<String>> {
    unsafe {
        let (mut p, mut n, mut total) = (null_mut(), 0, 0);
        ensure!(
            NetUserEnum(
                null(),
                1,
                FILTER_NORMAL_ACCOUNT,
                &mut p,
                u32::MAX,
                &mut n,
                &mut total,
                null_mut()
            ) == 0,
            "NetUserEnum"
        );
        let mut out = vec![];
        for i in 0..n {
            let row = &*p.cast::<USER_INFO_1>().add(i as usize);
            let u = string(row.usri1_name);
            if row.usri1_flags & UF_ACCOUNTDISABLE == 0
                && !matches!(
                    key(&u).as_str(),
                    "administrator"
                        | "guest"
                        | "defaultaccount"
                        | "wdagutilityaccount"
                        | "defaultapppool"
                        | "iusr"
                        | "iwam"
                        | "system"
                        | "администратор"
                        | "гость"
                        | "система"
                )
                && !u.ends_with('$')
                && !key(&u).starts_with("codexsandbox")
            {
                out.push(u)
            }
        }
        NetApiBufferFree(p.cast());
        out.sort();
        Ok(out)
    }
}
fn username(id: u32) -> Result<String> {
    unsafe {
        let (mut p, mut n) = (null_mut(), 0);
        ensure!(
            WTSQuerySessionInformationW(null_mut(), id, WTSUserName, &mut p, &mut n) != 0
                && !p.is_null(),
            "WTS"
        );
        let name = string(p);
        WTSFreeMemory(p.cast());
        ensure!(!name.is_empty(), "session");
        Ok(name)
    }
}
pub fn current() -> Result<String> {
    username(u32::MAX)
}
pub fn active() -> u32 {
    unsafe { WTSGetActiveConsoleSessionId() }
}
pub fn switch() -> Result<()> {
    ensure!(
        unsafe { WTSDisconnectSession(null_mut(), u32::MAX, 0) } != 0,
        "Нажмите Ctrl + Alt + Del и выберите смену пользователя"
    );
    Ok(())
}
pub fn install() -> Result<()> {
    let path = std::env::current_exe()?;
    ensure!(
        std::process::Command::new(r"C:\Windows\System32\sc.exe")
            .args([
                "create",
                NAME,
                "binPath=",
                &format!("\"{}\" --service", path.display()),
                "start=",
                "auto"
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .status()?
            .success(),
        "sc"
    );
    Ok(())
}
fn launch(id: u32) -> Result<OwnedHandle> {
    unsafe {
        let path = std::env::current_exe()?;
        let app = wide(&path.to_string_lossy());
        let mut line = wide(&format!(
            "\"{}\" --agent {}",
            path.display(),
            std::process::id()
        ));
        let mut token = null_mut();
        ensure!(WTSQueryUserToken(id, &mut token) != 0, "token");
        let token = OwnedHandle::from_raw_handle(token);
        let mut desk = wide(r"winsta0\default");
        let start = STARTUPINFOW {
            cb: std::mem::size_of::<STARTUPINFOW>() as _,
            lpDesktop: desk.as_mut_ptr(),
            ..Default::default()
        };
        let mut info = PROCESS_INFORMATION::default();
        let mut env = null_mut();
        ensure!(
            CreateEnvironmentBlock(&mut env, token.as_raw_handle(), 0) != 0,
            "environment"
        );
        let ok = CreateProcessAsUserW(
            token.as_raw_handle(),
            app.as_ptr(),
            line.as_mut_ptr(),
            null(),
            null(),
            0,
            CREATE_UNICODE_ENVIRONMENT,
            env,
            null(),
            &start,
            &mut info,
        );
        DestroyEnvironmentBlock(env);
        ensure!(ok != 0, "launch");
        CloseHandle(info.hThread);
        Ok(OwnedHandle::from_raw_handle(info.hProcess))
    }
}
pub fn unlock(pid: u32, password: &str) -> Result<()> {
    send_password(PIPE, pid, password)
}
fn send_password(name: &str, pid: u32, password: &str) -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .security_qos_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION)
        .open(name)?;
    let mut server = 0;
    ensure!(
        unsafe { GetNamedPipeServerProcessId(f.as_raw_handle(), &mut server) } != 0
            && pid == server,
        "Служба недоступна"
    );
    f.write_all(password.as_bytes())?;
    let mut reply = [0];
    f.read_exact(&mut reply)?;
    ensure!(reply[0] == 1, "Неверный пароль или превышен лимит попыток");
    Ok(())
}
fn listener() -> Result<()> {
    serve(
        PIPE,
        active,
        |id, password| {
            let u = username(id)?;
            change(|c| {
                ensure!(selected(c, &u) && verify(password, c), "denied");
                grant(c, &u, 10, None, now())
            })
        },
        None,
    )
}
fn serve(
    name: &str,
    console: impl Fn() -> u32,
    authorize: impl Fn(u32, &str) -> Result<()>,
    limit: Option<usize>,
) -> Result<()> {
    unsafe {
        let mut sd = null_mut();
        ensure!(
            Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide("D:P(A;;GA;;;SY)(A;;GRGW;;;IU)").as_ptr(),
                1,
                &mut sd,
                null_mut()
            ) != 0,
            "acl"
        );
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as _,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };
        let p = CreateNamedPipeW(
            wide(name).as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_REJECT_REMOTE_CLIENTS | PIPE_NOWAIT,
            1,
            128,
            256,
            1000,
            &sa,
        );
        LocalFree(sd);
        ensure!(p != INVALID_HANDLE_VALUE, "pipe");
        let mut file = std::fs::File::from_raw_handle(p);
        let mut attempts = Vec::<Instant>::new();
        let mut served = 0;
        loop {
            let connected = ConnectNamedPipe(p, null_mut());
            let err = GetLastError();
            if connected == 0 && err == ERROR_NO_DATA {
                DisconnectNamedPipe(p);
            }
            if connected == 0 && err != ERROR_PIPE_CONNECTED {
                std::thread::sleep(Wait::from_millis(50));
                continue;
            }
            let mut buf = [0; 256];
            let mut id = 0;
            for _ in 0..50 {
                if let Ok(n) = file.read(&mut buf) {
                    attempts.retain(|t| t.elapsed().as_secs() < 60);
                    let ok = attempts.len() < 5
                        && GetNamedPipeClientSessionId(p, &mut id) != 0
                        && id == console()
                        && {
                            attempts.push(Instant::now());
                            std::str::from_utf8(&buf[..n])
                                .is_ok_and(|password| authorize(id, password).is_ok())
                        };
                    if ok {
                        attempts.clear()
                    }
                    let _ = file.write_all(&[ok as u8]);
                    // Allow the client to read the response before disconnecting.
                    // A client that stops reading must not block other unlocks.
                    for _ in 0..50 {
                        std::thread::sleep(Wait::from_millis(10));
                        if PeekNamedPipe(p, null_mut(), 0, null_mut(), null_mut(), null_mut()) == 0
                        {
                            break;
                        }
                    }
                    break;
                }
                std::thread::sleep(Wait::from_millis(20));
            }
            DisconnectNamedPipe(p);
            served += 1;
            if limit == Some(served) {
                return Ok(());
            }
        }
    }
}

#[test]
fn isolated_password_channel() -> Result<()> {
    let name = format!(r"\\.\pipe\TimeScreenTest-{}", uuid::Uuid::new_v4());
    let server = name.clone();
    let password = hex::encode(random());
    let expected = password.clone();
    let thread = std::thread::spawn(move || {
        serve(
            &server,
            {
                let mut id = 0;
                ensure!(
                    unsafe { ProcessIdToSessionId(std::process::id(), &mut id) } != 0,
                    "session"
                );
                let count = std::cell::Cell::new(0);
                move || {
                    count.set(count.get() + 1);
                    if count.get() == 1 {
                        id + 1
                    } else {
                        id
                    }
                }
            },
            |_, s| {
                ensure!(s == expected, "denied");
                Ok(())
            },
            Some(3),
        )
    });
    for i in 0..3 {
        std::thread::sleep(Wait::from_millis(200));
        let result = send_password(
            &name,
            std::process::id(),
            if i == 1 { "incorrect" } else { &password },
        );
        if i < 2 {
            ensure!(
                result.unwrap_err().to_string().contains("пароль"),
                "pipe response"
            )
        } else {
            result?
        }
    }
    thread.join().unwrap()
}
windows_service::define_windows_service!(entry, start);
pub fn service() -> Result<()> {
    windows_service::service_dispatcher::start(NAME, entry)?;
    Ok(())
}
fn start(_: Vec<std::ffi::OsString>) {
    if worker().is_err() {
        std::process::exit(1)
    }
}
fn worker() -> Result<()> {
    let (tx, rx) = std::sync::mpsc::channel();
    let h = service_control_handler::register(NAME, move |event| match event {
        ServiceControl::Stop => {
            let _ = tx.send(());
            Reply::NoError
        }
        ServiceControl::Interrogate => Reply::NoError,
        _ => Reply::NotImplemented,
    })?;
    let mut s = ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: ServiceState::Running,
        controls_accepted: ServiceControlAccept::STOP,
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        wait_hint: Wait::ZERO,
        process_id: None,
    };
    h.set_service_status(s.clone())?;
    let listener_thread = std::thread::spawn(listener);
    std::thread::spawn(|| loop {
        let error = remote::sync().is_err();
        let delay = if error {
            30
        } else if config().is_ok_and(|c| c["enabled"] == true)
            && read("remote_state.json").is_ok_and(|s| s["paired"] == true)
        {
            15
        } else {
            30
        };
        for i in 1..=300 {
            std::thread::sleep(Wait::from_secs(1));
            if let Ok(r) = read("remote_state.json") {
                if r["enabled"] == true
                    && (r["registered"] != true && i >= 5
                        || i >= delay
                            && (error
                                || r["paired"] != true
                                || config().is_ok_and(|c| c["enabled"] == true)))
                {
                    break;
                }
            }
        }
    });
    let mut agents = std::collections::HashMap::<u32, OwnedHandle>::new();
    let mut last = (0, Instant::now());
    let mut b = read("break_state.json").unwrap_or(json!({}));
    loop {
        ensure!(
            !listener_thread.is_finished(),
            "Password channel unavailable"
        );
        let id = active();
        agents.retain(|_, h| unsafe { WaitForSingleObject(h.as_raw_handle(), 0) == WAIT_TIMEOUT });
        if let (Ok(c), Ok(u)) = (config(), username(id)) {
            let old = b.clone();
            let secs = if last.0 == id {
                last.1.elapsed().as_secs() as i64
            } else {
                0
            };
            tick(&c, &mut b, &u, now(), secs);
            if b != old {
                write("break_state.json", &b)?
            }
            if selected(&c, &u) && !agents.contains_key(&id) {
                if let Ok(p) = launch(id) {
                    agents.insert(id, p);
                }
            }
        }
        last = (id, Instant::now());
        if rx.recv_timeout(Wait::from_secs(2)).is_ok() {
            break;
        }
    }
    s.current_state = ServiceState::Stopped;
    s.controls_accepted = ServiceControlAccept::empty();
    h.set_service_status(s)?;
    Ok(())
}
