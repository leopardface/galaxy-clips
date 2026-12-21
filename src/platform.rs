use super::*;
use std::{mem::zeroed, ptr::null_mut as nil, sync::mpsc::Sender};
use windows_sys::Win32::{
    Foundation::*,
    Media::Audio::*,
    System::Threading::*,
    UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};
#[derive(Clone, Debug, Default)]
pub struct Target {
    pub pid: u32,
    pub exe: String,
    pub title: String,
    pub key: String,
    pub game: Option<String>,
}
fn escape(s: &str) -> String {
    s.replace('#', "#22").replace(':', "#3A")
}
unsafe extern "system" fn window(h: HWND, arg: LPARAM) -> BOOL {
    if IsWindowVisible(h) == 0 {
        return 1;
    }
    let mut t = [0u16; 1024];
    let len = GetWindowTextW(h, t.as_mut_ptr(), 1024);
    if len < 1 {
        return 1;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    if pid == 0 || pid == std::process::id() {
        return 1;
    }
    let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if proc.is_null() {
        return 1;
    }
    let mut buf = [0u16; 2048];
    let mut n = 2048;
    let ok = QueryFullProcessImageNameW(proc, 0, buf.as_mut_ptr(), &mut n);
    CloseHandle(proc);
    if ok == 0 {
        return 1;
    }
    let path = String::from_utf16_lossy(&buf[..n as usize]);
    let Some(file) = Path::new(&path).file_name() else {
        return 1;
    };
    let exe = file.to_string_lossy().into_owned();
    let title = String::from_utf16_lossy(&t[..len as usize]);
    let cl = GetClassNameW(h, t.as_mut_ptr(), 1024);
    let class = String::from_utf16_lossy(&t[..cl as usize]);
    let key = format!("{}:{}:{}", escape(&title), escape(&class), escape(&exe));
    let v = &mut *(arg as *mut Vec<Target>);
    v.push(Target {
        pid,
        exe,
        title,
        key,
        game: None,
    });
    1
}
pub fn targets(custom: &str) -> Vec<Target> {
    let mut v: Vec<Target> = vec![];
    unsafe {
        EnumWindows(Some(window), (&mut v as *mut Vec<Target>) as isize);
    }
    for t in &mut v {
        t.game = game(&t.exe, &t.title, custom)
    }
    v
}
pub fn chime(shot: bool) {
    let sound: &'static [u8] = if shot {
        include_bytes!("../Assets/screenshot.wav")
    } else {
        include_bytes!("../Assets/replay.wav")
    };
    unsafe {
        PlaySoundW(
            sound.as_ptr().cast(),
            nil(),
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
}
pub enum Event {
    Save,
    Shot,
    Show,
    Exit,
    Warning(String),
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn keys(tx: Sender<Event>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || unsafe {
        let send = |e| {
            let _ = tx.send(e);
            ctx.request_repaint();
        };
        let h = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            wide("Galaxy Clips Controls").as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            nil(),
            nil(),
            nil(),
        );
        let mut icon: NOTIFYICONDATAW = zeroed();
        icon.cbSize = std::mem::size_of_val(&icon) as _;
        icon.hWnd = h;
        icon.uID = 1;
        icon.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        icon.uCallbackMessage = WM_APP + 22;
        let p = std::env::current_exe()
            .unwrap()
            .with_file_name("Assets")
            .join("galaxy.ico");
        icon.hIcon = LoadImageW(
            nil(),
            wide(&p.to_string_lossy()).as_ptr(),
            IMAGE_ICON,
            32,
            32,
            LR_LOADFROMFILE,
        );
        if icon.hIcon.is_null() {
            icon.hIcon = LoadIconW(nil(), IDI_APPLICATION)
        }
        for (dst, src) in icon
            .szTip
            .iter_mut()
            .zip(wide("Galaxy Clips  •  Double-click to open"))
        {
            *dst = src
        }
        if h.is_null() || Shell_NotifyIconW(NIM_ADD, &icon) == 0 {
            send(Event::Warning("Tray unavailable".into()))
        }
        for (id, key) in [(11, VK_F11), (12, VK_F12)] {
            if RegisterHotKey(nil(), id, MOD_NOREPEAT, key as u32) == 0 {
                send(Event::Warning(format!("F{id} is in use by another app")))
            }
        }
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, nil(), 0, 0) > 0 {
            if msg.message == WM_HOTKEY {
                send(if msg.wParam == 11 {
                    Event::Save
                } else {
                    Event::Shot
                });
                continue;
            }
            if msg.message == icon.uCallbackMessage {
                match msg.lParam as u32 {
                    WM_LBUTTONDBLCLK => send(Event::Show),
                    WM_RBUTTONUP => {
                        let menu = CreatePopupMenu();
                        AppendMenuW(menu, MF_STRING, 1, wide("Open Galaxy Clips").as_ptr());
                        AppendMenuW(menu, MF_STRING, 2, wide("Exit").as_ptr());
                        let mut pt = zeroed();
                        GetCursorPos(&mut pt);
                        SetForegroundWindow(h);
                        let id = TrackPopupMenu(
                            menu,
                            TPM_RETURNCMD | TPM_RIGHTBUTTON,
                            pt.x,
                            pt.y,
                            0,
                            h,
                            nil(),
                        );
                        DestroyMenu(menu);
                        if id == 1 {
                            send(Event::Show)
                        }
                        if id == 2 {
                            Shell_NotifyIconW(NIM_DELETE, &icon);
                            send(Event::Exit);
                            break;
                        }
                    }
                    _ => {}
                }
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}
