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
    pub path: String,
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
        path,
        title,
        key,
        game: None,
    });
    1
}
fn installed_game(path: &str, exe: &str, title: &str) -> Option<String> {
    let lower = exe.to_ascii_lowercase();
    let title_lower = title.to_ascii_lowercase();
    if ["launcher", "uninstall", "setup", "crash", "reporter", "anticheat", "anti-cheat", "bootstrap", "webhelper", "redist", "configtool", "updater"].iter().any(|s| lower.contains(s)) ||
        ["easy anti-cheat", "battleye launcher", "crash reporter"].iter().any(|s| title_lower.contains(s)) {
        return None;
    }
    let parts: Vec<&str> = path.split(['\\', '/']).filter(|s| !s.is_empty()).collect();
    for (i, part) in parts.iter().enumerate() {
        let root = if part.eq_ignore_ascii_case("steamapps") && parts.get(i+1).is_some_and(|s| s.eq_ignore_ascii_case("common")) {
            i+2
        } else if ["Epic Games", "GOG Games", "XboxGames", "Ubisoft Games", "EA Games", "Origin Games", "Battle.net Games"].iter().any(|s| part.eq_ignore_ascii_case(s)) {
            i+1
        } else { continue; };
        if root + 1 < parts.len() {
            let name = parts[root];
            if !["Launcher", "Steamworks Shared", "SteamVR", "Epic Online Services", "EA Desktop", "Ubisoft Connect", "GOG Galaxy"].iter().any(|s| name.eq_ignore_ascii_case(s)) {
                return Some(name.to_owned());
            }
        }
    }
    if lower.ends_with("-win64-shipping.exe") || lower.ends_with("-win64-test.exe") {
        return Some(title.trim().to_owned());
    }
    None
}
#[cfg(test)]
mod detection_tests {
    use super::*;
    #[test]
    fn installed_games_and_launchers() {
        assert_eq!(installed_game(r"D:\SteamLibrary\steamapps\common\Example Game\bin\game.exe", "game.exe", "Example"), Some("Example Game".into()));
        assert_eq!(installed_game(r"C:\Epic Games\Example\game.exe", "game.exe", "Example"), Some("Example".into()));
        assert_eq!(installed_game(r"D:\SteamLibrary\steamapps\common\Example\launcher.exe", "launcher.exe", "Launcher"), None);
        assert_eq!(installed_game(r"C:\Windows\notepad.exe", "notepad.exe", "Notepad"), None);
    }
}
pub fn targets(custom: &str) -> Vec<Target> {
    let mut v: Vec<Target> = vec![];
    unsafe {
        EnumWindows(Some(window), (&mut v as *mut Vec<Target>) as isize);
    }
    for t in &mut v {
        t.game = game(&t.exe, &t.title, custom).or_else(|| installed_game(&t.path, &t.exe, &t.title))
    }
    let mut foreground = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut foreground); }
    v.sort_by_key(|t| (t.game.is_none(), t.pid != foreground));
    v
}
pub fn chime(shot: bool) {
    let sound: &'static [u8] = if shot {
        include_bytes!("../Assets/screenshot.wav")
    } else {
        include_bytes!("../Assets/replay.wav")
    };
    std::thread::spawn(move || unsafe {
        if PlaySoundW(sound.as_ptr().cast(), nil(), SND_MEMORY | SND_NODEFAULT) == 0 {
            if windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(0xFFFFFFFF) == 0 {
                windows_sys::Win32::System::Diagnostics::Debug::Beep(if shot { 1050 } else { 750 }, 160);
            }
        }
    });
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
pub fn key_name(k: u32) -> String {
    match k {
        112..=135 => format!("F{}", k - 111),
        96..=105 => format!("Num {}", k - 96),
        48..=57 | 65..=90 => (k as u8 as char).to_string(),
        _ => format!("VK {k}"),
    }
}
pub fn shortcut([k, m]: [u32; 2]) -> String {
    let mut parts = vec![];
    for (flag, title) in [(2, "Ctrl"), (1, "Alt"), (4, "Shift"), (8, "Win")] {
        if m & flag != 0 {
            parts.push(title.to_string())
        }
    }
    parts.push(key_name(k));
    parts.join("+")
}
pub fn rebind(tid: u32, keys: [[u32; 2]; 2]) -> Res<()> {
    let pack = |[k, m]: [u32; 2]| (m << 16) | k;
    if unsafe {
        PostThreadMessageW(
            tid,
            WM_APP + 55,
            pack(keys[0]) as usize,
            pack(keys[1]) as isize,
        )
    } == 0
    {
        return Err("Could not update shortcuts. Restart Galaxy Clips.".into());
    }
    Ok(())
}
struct TrayContext {
    ui_thread: u32,
    tx: Sender<Event>,
    ctx: eframe::egui::Context,
}
unsafe extern "system" fn tray_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_APP + 22 {
        let state = GetWindowLongPtrW(h, GWLP_USERDATA) as *const TrayContext;
        if state.is_null() { return 0; }
        let state = &*state;
        let send = |event| { let _ = state.tx.send(event); state.ctx.request_repaint(); };
        let open = || {
            // A hidden viewport may not repaint to process Event::Show on its own.
            let title = format!("Galaxy Clips {}", update::label(update::VERSION));
            let window = FindWindowW(nil(), wide(&title).as_ptr());
            if !window.is_null() && GetWindowThreadProcessId(window, nil()) == state.ui_thread {
                let mode = if IsIconic(window) != 0 { SW_RESTORE } else { SW_SHOW };
                ShowWindowAsync(window, mode);
                SetForegroundWindow(window);
            }
            send(Event::Show);
        };
        match (lp as u32) & 0xffff {
            WM_LBUTTONUP => open(),
            WM_RBUTTONUP | WM_CONTEXTMENU => {
                let menu = CreatePopupMenu();
                if !menu.is_null() {
                    AppendMenuW(menu, MF_STRING, 1, wide("Open Galaxy Clips").as_ptr());
                    AppendMenuW(menu, MF_STRING, 2, wide("Exit").as_ptr());
                    let mut pt = zeroed();
                    GetCursorPos(&mut pt);
                    SetForegroundWindow(h);
                    let id = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, nil());
                    PostMessageW(h, WM_NULL, 0, 0);
                    DestroyMenu(menu);
                    if id == 1 { open(); }
                    if id == 2 { send(Event::Exit); PostQuitMessage(0); }
                }
            }
            _ => {}
        }
        return 0;
    }
    DefWindowProcW(h, msg, wp, lp)
}
static TOAST_GAME: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
pub fn toast_game(name: Option<String>) {
    if let Ok(mut game) = TOAST_GAME.lock() { *game = name; }
}
fn toast_art(name: &str, bg: u32) -> Option<Vec<u8>> {
    use sha2::{Digest,Sha256};
    let dir = config_path().with_file_name("Artwork").join(format!("{:x}",Sha256::digest(name.trim().to_lowercase().as_bytes())));
    for file in ["custom-2","steam-2"] {
        let path=dir.join(file);
        let Ok(bytes)=std::fs::read(path) else {continue};
        let Ok(im)=image::load_from_memory(&bytes) else {continue};
        let im=im.resize_to_fill(330,90,image::imageops::FilterType::Triangle).to_rgb8();
        let mut pixels=Vec::with_capacity(330*90*4);
        for (x,_,p) in im.enumerate_pixels() {
            let t=((x as f32-100.)/230.).clamp(0.,1.)*0.55;
            for (v,shift) in [(p[2],16),(p[1],8),(p[0],0)] {
                pixels.push((v as f32*t+((bg>>shift)&255) as f32*(1.-t)) as u8);
            }
            pixels.push(0);
        }
        return Some(pixels);
    }
    None
}
struct ToastPaint {
    label: Vec<u16>,
    game: Vec<u16>,
    art: Option<Vec<u8>>,
    started: std::time::Instant,
    background: u32,
    foreground: u32,
    accent: u32,
}
unsafe extern "system" fn toast_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    use windows_sys::Win32::Graphics::Gdi::*;
    if msg == WM_PAINT {
        let mut ps: PAINTSTRUCT = zeroed();
        let dc = BeginPaint(h, &mut ps);
        let data = GetWindowLongPtrW(h, GWLP_USERDATA) as *const ToastPaint;
        if !data.is_null() && !dc.is_null() {
            let data = &*data;
            let mut area: RECT = zeroed();
            GetClientRect(h, &mut area);
            let bg = CreateSolidBrush(data.background);
            FillRect(dc, &area, bg);
            DeleteObject(bg);
            if let Some(pixels)=&data.art {
                let mut info: BITMAPINFO=zeroed();
                info.bmiHeader.biSize=std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                info.bmiHeader.biWidth=330; info.bmiHeader.biHeight=-90;
                info.bmiHeader.biPlanes=1; info.bmiHeader.biBitCount=32;
                StretchDIBits(dc,0,0,330,90,0,0,330,90,pixels.as_ptr().cast(),&info,DIB_RGB_COLORS,SRCCOPY);
            }
            let accent = CreateSolidBrush(data.accent);
            let stripe = RECT { left: 0, top: 0, right: 4, bottom: area.bottom };
            FillRect(dc, &stripe, accent);
            let badge = RECT { left: 17, top: 17, right: 57, bottom: 57 };
            FillRect(dc, &badge, accent);
            let progress=1.-(data.started.elapsed().as_secs_f32()/3.).clamp(0.,1.);
            let timer=RECT {left:12,top:area.bottom-4,right:12+((area.right-24) as f32*progress) as i32,bottom:area.bottom-2};
            FillRect(dc,&timer,accent);
            DeleteObject(accent);
            SetBkMode(dc, TRANSPARENT as i32);
            let font = |height, weight| CreateFontW(height,0,0,0,weight,0,0,0,1,0,0,5,0,wide("Segoe UI").as_ptr());
            let title_font = font(-19,600);
            let small_font = font(-12,500);
            let old = SelectObject(dc, title_font);
            let luminance = (data.accent & 255)*299 + ((data.accent>>8)&255)*587 + ((data.accent>>16)&255)*114;
            SetTextColor(dc, if luminance > 155000 {0} else {0xffffff});
            let symbol = if data.label == wide("Capture failed") { "!" } else if data.label == wide("Saving clip...") { "…" } else if data.label == wide("Screenshot taken") { "▣" } else { "✓" };
            TextOutW(dc, 29, 25, wide(symbol).as_ptr(), 1);
            SetTextColor(dc, data.foreground);
            TextOutW(dc, 71, 31, data.label.as_ptr(), (data.label.len()-1) as i32);
            SelectObject(dc, small_font);
            SetTextColor(dc, data.accent);
            TextOutW(dc, 72, 13, wide("GALAXY CLIPS").as_ptr(), 12);
            SetTextColor(dc,data.foreground);
            TextOutW(dc,72,57,data.game.as_ptr(),(data.game.len()-1) as i32);
            SelectObject(dc, old);
            DeleteObject(title_font);
            DeleteObject(small_font);
        }
        EndPaint(h, &ps);
        return 0;
    }
    if msg == WM_MOUSEACTIVATE { return MA_NOACTIVATE as LRESULT; }
    DefWindowProcW(h,msg,wp,lp)
}
pub fn keys(tx: Sender<Event>, ctx: eframe::egui::Context, initial: [[u32; 2]; 2]) -> u32 {
    let ui_thread = unsafe { GetCurrentThreadId() };
    let (ready, thread_id) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        let send = |e| {
            let _ = tx.send(e);
            ctx.request_repaint();
        };
        let state = Box::new(TrayContext { ui_thread, tx: tx.clone(), ctx: ctx.clone() });
        let class = wide("GalaxyClipsTrayWindow");
        let instance = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(nil());
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(tray_proc);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let toast_class = wide("GalaxyClipsToastWindow");
        wc.lpfnWndProc = Some(toast_proc);
        wc.lpszClassName = toast_class.as_ptr();
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            wide("Galaxy Clips Controls").as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            nil(),
            nil(),
            nil(),
            nil(),
        );
        if !h.is_null() { SetWindowLongPtrW(h, GWLP_USERDATA, &*state as *const TrayContext as isize); }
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
        let register = |keys: [[u32; 2]; 2]| {
            let mut failures = vec![];
            for (idx, [key, mods]) in keys.into_iter().enumerate() {
                if RegisterHotKey(nil(), 11 + idx as i32, MOD_NOREPEAT | mods, key) == 0 {
                    failures.push(shortcut([key, mods]))
                }
            }
            send(Event::Warning(if failures.is_empty() {
                String::new()
            } else {
                format!(
                    "Shortcut unavailable: {}. Choose another in Settings.",
                    failures.join(", ")
                )
            }));
        };
        register(initial);
        let _ = ready.send(GetCurrentThreadId());
        let mut popup: HWND = nil();
        let mut popup_timer = 0usize;
        let mut paint: Option<Box<ToastPaint>> = None;
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, nil(), 0, 0) > 0 {
            if msg.message == WM_APP + 56 {
                if popup_timer != 0 { KillTimer(nil(), popup_timer); }
                if !popup.is_null() { DestroyWindow(popup); }
                let label = match msg.wParam {
                    1 => "Screenshot taken",
                    2 => "Saving clip...",
                    3 => "Capture failed",
                    _ => "Clip saved",
                };
                if msg.wParam <= 1 { chime(msg.wParam == 1); }
                let visuals = ctx.style().visuals.clone();
                let rgb = |c: eframe::egui::Color32| c.r() as u32 | ((c.g() as u32)<<8) | ((c.b() as u32)<<16);
                let game=TOAST_GAME.lock().ok().and_then(|g|g.clone()).unwrap_or_default();
                let background=rgb(visuals.window_fill);
                paint = Some(Box::new(ToastPaint { label: wide(label), game: wide(&game), art: toast_art(&game,background), started: std::time::Instant::now(), background, foreground: rgb(visuals.strong_text_color()), accent: rgb(visuals.selection.bg_fill) }));
                popup = CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                    toast_class.as_ptr(), wide(label).as_ptr(),
                    WS_POPUP,
                    20, 20, 330, 90, nil(), nil(), instance, nil()
                );
                if !popup.is_null() {
                    SetWindowLongPtrW(popup, GWLP_USERDATA, &**paint.as_ref().unwrap() as *const ToastPaint as isize);
                    let region = windows_sys::Win32::Graphics::Gdi::CreateRoundRectRgn(0,0,331,91,16,16);
                    if !region.is_null() && windows_sys::Win32::Graphics::Gdi::SetWindowRgn(popup,region,1)==0 {
                        windows_sys::Win32::Graphics::Gdi::DeleteObject(region);
                    }
                    SetLayeredWindowAttributes(popup,0,255,LWA_ALPHA);
                    SetWindowPos(popup, HWND_TOPMOST, 20, 20, 330, 90, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                    windows_sys::Win32::Graphics::Gdi::UpdateWindow(popup);
                    popup_timer = SetTimer(nil(), 0, 50, None);
                } else if !h.is_null() {
                    let mut notice = icon;
                    notice.uFlags = NIF_INFO;
                    for (dst, src) in notice.szInfoTitle.iter_mut().zip(wide("Galaxy Clips")) { *dst = src; }
                    for (dst, src) in notice.szInfo.iter_mut().zip(wide(label)) { *dst = src; }
                    notice.dwInfoFlags = NIIF_INFO;
                    Shell_NotifyIconW(NIM_MODIFY, &notice);
                }
                continue;
            }
            if msg.message == WM_TIMER && msg.hwnd.is_null() && msg.wParam == popup_timer {
                if paint.as_ref().is_some_and(|p|p.started.elapsed().as_millis()<3000) {
                    if !popup.is_null() {
                        let ms=paint.as_ref().unwrap().started.elapsed().as_millis() as f32;
                        let alpha=(ms/150.).min((3000.-ms)/220.).clamp(0.,1.);
                        SetLayeredWindowAttributes(popup,0,(alpha*255.) as u8,LWA_ALPHA);
                        windows_sys::Win32::Graphics::Gdi::InvalidateRect(popup,nil(),0);
                    }
                    continue;
                }
                KillTimer(nil(), msg.wParam);
                popup_timer = 0;
                if !popup.is_null() { DestroyWindow(popup); popup = nil(); }
                continue;
            }
            if msg.message == WM_APP + 55 {
                UnregisterHotKey(nil(), 11);
                UnregisterHotKey(nil(), 12);
                let unpack = |value: u32| [value & 65535, value >> 16];
                register([unpack(msg.wParam as u32), unpack(msg.lParam as u32)]);
                continue;
            }
            if msg.message == WM_HOTKEY {
                send(if msg.wParam == 11 {
                    Event::Save
                } else {
                    Event::Shot
                });
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if popup_timer != 0 { KillTimer(nil(), popup_timer); }
        if !popup.is_null() { DestroyWindow(popup); }
        Shell_NotifyIconW(NIM_DELETE, &icon);
        if !h.is_null() { DestroyWindow(h); }
    });
    thread_id.recv().unwrap_or(0)
}

pub fn notify_state(thread: u32, state: usize) {
    unsafe { PostThreadMessageW(thread, WM_APP + 56, state, 0); }
}
pub fn notify(thread: u32, screenshot: bool) {
    unsafe {
        PostThreadMessageW(thread, WM_APP + 56, screenshot as usize, 0);
    }
}
pub fn startup(enabled: bool) -> Res<()> {
    use std::os::windows::process::CommandExt;
    let reg = PathBuf::from(std::env::var_os("SystemRoot").ok_or("Missing Windows path")?)
        .join("System32/reg.exe");
    let mut c = Command::new(reg);
    c.creation_flags(0x08000000).args([
        if enabled { "add" } else { "delete" },
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
        "/v",
        "GalaxyClipsRust",
        "/f",
    ]);
    if enabled {
        c.args([
            "/t",
            "REG_SZ",
            "/d",
            &format!("\"{}\"", std::env::current_exe().map_err(err)?.display()),
        ]);
    }
    if c.output().map_err(err)?.status.success() {
        Ok(())
    } else {
        Err("Windows could not change startup preferences".into())
    }
}

// Keep native caption controls, resizing and Snap Layouts. Older versions of
// Windows ignore unsupported DWM attributes and retain the system caption.
pub fn theme_caption(title: &str, background: [u8;4], text: [u8;4], dark: bool) -> bool {
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(hwnd: HWND, attribute: u32, value: *const u32, size: u32) -> i32;
    }
    let rgb = |[r,g,b,_]: [u8;4]| u32::from_le_bytes([r,g,b,0]);
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), wide(title).as_ptr());
        if hwnd.is_null() || GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) != GetCurrentThreadId() {
            return false;
        }
        for (attribute, value) in [(20, u32::from(dark)), (35, rgb(background)), (36, rgb(text))] {
            let _ = DwmSetWindowAttribute(hwnd, attribute, &value, 4);
        }
    }
    true
}
