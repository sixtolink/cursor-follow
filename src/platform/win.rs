//! Windows 平台层：覆盖层窗口、鼠标钩子、托盘与菜单、热键、开机自启、ini、声音播放、DPI、指针替代。
//! 代码从 main.rs / pointer.rs / sound.rs 原样搬入，逻辑不改，只改签名（docs/架构/平台抽象层.md §3 各条「Windows 映射」、§8 清单）。
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, Ordering::Relaxed};

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, ERROR_ALREADY_EXISTS, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::System::WindowsProgramming::{GetPrivateProfileStringW, WritePrivateProfileStringW};
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::{ShellExecuteW, Shell_NotifyIconW, NOTIFYICONDATAW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_MODIFY, NIM_DELETE, NIF_INFO, NIIF_INFO};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::{icon, take_events, Desktop, Event, Flow, Frame, Hotkey, InitError, Input, MenuItem, PcmSink};
use crate::pointer;

const WM_TRAY: u32 = WM_APP + 1;
/// 后台线程投递到 platform::post() 的事件邮箱的唤醒消息（原 WM_COAT / WM_UPDATE 的后继）。
const WM_WAKE: u32 = WM_APP + 2;

static WIN: AtomicIsize = AtomicIsize::new(0);
static MSGW: AtomicIsize = AtomicIsize::new(0);
static LIVE: AtomicBool = AtomicBool::new(false);
static BUTTONS: AtomicU32 = AtomicU32::new(0);
static PRESSED: AtomicU32 = AtomicU32::new(0);
static WHEEL: AtomicI32 = AtomicI32::new(0);

// wndproc → handler 的桥：run() 进入时写入裸指针，与原 DESKTOP thread_local 同构，只在 run() 存活期有效。
thread_local! {
    static DESK: Cell<isize> = const { Cell::new(0) };
    static HANDLER: Cell<Option<*mut dyn FnMut(&mut dyn Desktop, Event) -> Flow>> = const { Cell::new(None) };
    static IN_HANDLER: Cell<bool> = const { Cell::new(false) };
    static QUEUED: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
}

fn desktop_ptr() -> Option<*mut WinDesktop> {
    let desk = DESK.get();
    (desk != 0).then(|| desk as *mut WinDesktop)
}

/// handler 执行期间（ShowWindow、TrackPopupMenuEx、MessageBox 的嵌套循环）再进来的事件排队，返回后依序派发；Tick 丢弃。
fn dispatch(ev: Event) {
    if IN_HANDLER.get() {
        if !matches!(ev, Event::Tick) { QUEUED.with(|q| q.borrow_mut().push_back(ev)); }
        return;
    }
    let (Some(desk), Some(handler)) = (desktop_ptr(), HANDLER.get()) else { return };
    IN_HANDLER.set(true);
    let flow = unsafe { (*handler)(&mut *desk, ev) };
    IN_HANDLER.set(false);
    if flow == Flow::Exit { unsafe { (*desk).exiting = true; } }
    loop {
        if unsafe { (*desk).exiting } { QUEUED.with(|q| q.borrow_mut().clear()); break; }
        let Some(next) = QUEUED.with(|q| q.borrow_mut().pop_front()) else { break };
        dispatch(next);
    }
}

fn quit_request() {
    if let Some(desk) = desktop_ptr() { unsafe { (*desk).exiting = true; } }
    unsafe { PostQuitMessage(0); }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => { dispatch(Event::Hotkey(wp as u32)); 0 }
        WM_TRAY => {
            match lp as u32 {
                WM_LBUTTONUP => dispatch(Event::TrayClick),
                WM_RBUTTONUP | WM_CONTEXTMENU => dispatch(Event::TrayMenu),
                _ => {}
            }
            0
        }
        WM_COMMAND => { dispatch(Event::Menu((wp & 0xFFFF) as u32)); 0 }
        WM_WAKE => { for ev in take_events() { dispatch(ev); } 0 }
        WM_CLOSE | WM_DESTROY => { quit_request(); 0 }
        WM_ENDSESSION if wp != 0 => { quit_request(); 0 }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }

fn ini_path(exe: &std::path::Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    exe.with_file_name("MeowFollow.ini").as_os_str().encode_wide().chain([0]).collect()
}
fn ini_get(exe: &std::path::Path, key: &str, def: i32) -> i32 {
    unsafe { let mut buf = [0u16; 32]; GetPrivateProfileStringW(wide("cat").as_ptr(), wide(key).as_ptr(), wide(&def.to_string()).as_ptr(), buf.as_mut_ptr(), 32, ini_path(exe).as_ptr());
        String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(32)]).parse().unwrap_or(def) }
}
fn ini_try_get(exe: &std::path::Path, key: &str, def: i32) -> std::io::Result<i32> {
    // GetPrivateProfileStringW 遇到独占锁也返回默认值。只有确实缺键、缺文件时才采用默认值。
    match std::fs::File::open(exe.with_file_name("MeowFollow.ini")) {
        Ok(_file) => Ok(ini_get(exe, key, def)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(def),
        Err(e) => Err(e),
    }
}
fn ini_set(exe: &std::path::Path, key: &str, val: i32) { unsafe { WritePrivateProfileStringW(wide("cat").as_ptr(), wide(key).as_ptr(), wide(&val.to_string()).as_ptr(), ini_path(exe).as_ptr()); } }

// 每次显示使用独立的计时器 ID；KillTimer 不会清除已排队的 WM_TIMER，陈旧的按 id 丢弃。
struct Layer { hdc: HDC, bmp: HBITMAP, bits: *mut u8, width: i32, height: i32 }
impl Drop for Layer {
    fn drop(&mut self) { unsafe { DeleteDC(self.hdc); DeleteObject(self.bmp); } }
}
impl Layer {
    fn new(width: i32, height: i32) -> Option<Layer> { unsafe {
        let hdc = CreateCompatibleDC(0); let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32; bmi.bmiHeader.biWidth = width; bmi.bmiHeader.biHeight = -height; bmi.bmiHeader.biPlanes = 1; bmi.bmiHeader.biBitCount = 32; bmi.bmiHeader.biCompression = BI_RGB as u32;
        if hdc == 0 { return None; }
        let mut bits: *mut c_void = null_mut();
        let bmp = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, 0, 0);
        if bmp == 0 || bits.is_null() || SelectObject(hdc, bmp) == 0 {
            DeleteDC(hdc);
            if bmp != 0 { DeleteObject(bmp); }
            return None;
        }
        Some(Layer { hdc, bmp, bits: bits.cast(), width, height })
    } }

    fn present(&self, hwnd: HWND, x: i32, y: i32) -> bool { unsafe {
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let size = SIZE { cx: self.width, cy: self.height };
        let dst = POINT { x, y };
        let src = POINT { x: 0, y: 0 };
        UpdateLayeredWindow(hwnd, 0, &dst, &size, self.hdc, &src, 0, &blend, ULW_ALPHA) != 0
    } }
}

fn make_window(hinst: HINSTANCE, class: &str, w: i32, h: i32) -> HWND { unsafe {
    let name = wide(class);
    let wc = WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, style: 0, lpfnWndProc: Some(wndproc), cbClsExtra: 0, cbWndExtra: 0, hInstance: hinst, hIcon: 0, hCursor: 0, hbrBackground: 0, lpszMenuName: null(), lpszClassName: name.as_ptr(), hIconSm: 0 };
    RegisterClassExW(&wc);
    CreateWindowExW(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, name.as_ptr(), name.as_ptr(), WS_POPUP, 0, 0, w, h, 0, 0, hinst, null()) } }
// 托盘菜单相关的窗口不用点击穿透：主窗口本身仍穿透，菜单由 TrackPopupMenuEx 自己接收。
fn make_msg_window(hinst: HINSTANCE, class: &str) -> HWND { unsafe {
    let name = wide(class);
    let wc = WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, style: 0, lpfnWndProc: Some(wndproc), cbClsExtra: 0, cbWndExtra: 0, hInstance: hinst, hIcon: 0, hCursor: 0, hbrBackground: 0, lpszMenuName: null(), lpszClassName: name.as_ptr(), hIconSm: 0 };
    RegisterClassExW(&wc);
    CreateWindowExW(WS_EX_TOOLWINDOW, name.as_ptr(), name.as_ptr(), WS_POPUP, 0, 0, 0, 0, 0, 0, hinst, null()) } }

// 只有窗口线程接触这些资源。
pub struct WinDesktop {
    exepath: std::path::PathBuf,
    win: HWND,
    msgw: HWND,
    nid: NOTIFYICONDATAW,
    hook: HHOOK,
    timer: usize,
    layer: Option<Layer>,
    pointer: pointer::Pointer,
    scale: f32,
    menu: Vec<MenuItem>,
    hotkeys: Vec<u32>,
    exiting: bool,
}

fn reset_latches() {
    BUTTONS.store(0, Relaxed);
    PRESSED.store(0, Relaxed);
    WHEEL.store(0, Relaxed);
}

impl WinDesktop {
    /// SetWindowsHookExW(WH_MOUSE_LL) + SetTimer(15ms)。失败路径与原 Desktop::start 一致。
    unsafe fn start(&mut self) -> bool {
        reset_latches();
        self.timer = self.timer.wrapping_add(1).max(1);
        self.hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), GetModuleHandleW(null()), 0);
        if self.hook == 0 { return false; }
        LIVE.store(true, Relaxed);
        if SetTimer(self.msgw, self.timer, 15, None) == 0 {
            self.release(false);
            return false;
        }
        // SendMessage 可能在 GetMessageW 内部调用 wndproc，不会自动返回一条队列消息。
        if PostMessageW(self.msgw, WM_TIMER, self.timer, 0) == 0 {
            self.stop();
            return false;
        }
        true
    }

    unsafe fn release(&mut self, timer_started: bool) {
        let timer_ok = !timer_started || KillTimer(self.msgw, self.timer) != 0;
        let hook_ok = UnhookWindowsHookEx(self.hook) != 0;
        self.hook = 0;
        LIVE.store(false, Relaxed);
        if !timer_ok || !hook_ok {
            // 不能确认已解绑时，禁止再次安装，交由线程退出释放系统资源。
            self.exiting = true;
            PostQuitMessage(1);
        }
    }

    unsafe fn stop(&mut self) {
        self.release(true);
        reset_latches();
        ShowWindow(self.win, SW_HIDE);
    }

    fn popup(&mut self) { unsafe {
        let menu = build_menu(&self.menu);
        let mut pt = POINT { x: 0, y: 0 }; GetCursorPos(&mut pt);
        SetForegroundWindow(self.msgw);
        TrackPopupMenuEx(menu, TPM_LEFTALIGN | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, self.msgw, null());
        PostMessageW(self.msgw, WM_NULL, 0, 0);
        DestroyMenu(menu);
    } }
}

/// 按快照建 HMENU：勾选 → MF_CHECKED，子菜单 → MF_POPUP，分隔 → MF_SEPARATOR。与原 show_menu 的 AppendMenuW 调用一致。
unsafe fn build_menu(items: &[MenuItem]) -> HMENU {
    let menu = CreatePopupMenu();
    for item in items {
        match item {
            MenuItem::Separator => { AppendMenuW(menu, MF_SEPARATOR, 0, null()); }
            MenuItem::Item { id, label, checked, enabled } => {
                let flags = MF_STRING | if *checked { MF_CHECKED } else { 0 } | if *enabled { 0 } else { MF_GRAYED | MF_DISABLED };
                AppendMenuW(menu, flags, *id as usize, wide(label).as_ptr());
            }
            MenuItem::Sub { label, items } => {
                let sub = build_menu(items);
                AppendMenuW(menu, MF_POPUP, sub as usize, wide(label).as_ptr());
            }
        }
    }
    menu
}

impl Desktop for WinDesktop {
    fn run(&mut self, handler: &mut dyn FnMut(&mut dyn Desktop, Event) -> Flow) {
        DESK.with(|d| d.set(self as *mut WinDesktop as isize));
        // 借用只在 run() 存活期有效：擦掉生命周期存进 thread_local，退出 run() 置回 None（与现状 DESKTOP 同构）。
        let handler: &'static mut dyn FnMut(&mut dyn Desktop, Event) -> Flow = unsafe { std::mem::transmute(handler) };
        HANDLER.with(|h| h.set(Some(handler as *mut dyn FnMut(&mut dyn Desktop, Event) -> Flow)));
        IN_HANDLER.with(|c| c.set(false));
        QUEUED.with(|q| q.borrow_mut().clear());
        // 不重置 exiting：进入 run() 之前的首次 sync 若已无法确认解绑，WM_QUIT 已在队列里，第一轮 GetMessage 就会结束循环（现状）。
        let mut msg: MSG = unsafe { zeroed() };
        while unsafe { GetMessageW(&mut msg, 0, 0, 0) } > 0 {
            // WM_TIMER 只在外层 GetMessage 循环里变成 Tick；菜单的嵌套循环把它交给 DefWindowProc，动画停住（现状）。
            if msg.message == WM_TIMER && msg.hwnd == self.msgw {
                if msg.wParam == self.timer && self.hook != 0 { dispatch(Event::Tick); }
            } else {
                unsafe { TranslateMessage(&msg); DispatchMessageW(&msg); }
            }
            if self.exiting { break; }
        }
        HANDLER.with(|h| h.set(None));
        QUEUED.with(|q| q.borrow_mut().clear());
        DESK.with(|d| d.set(0));
    }

    fn present(&mut self, frame: Frame<'_>, x: i32, y: i32) -> bool {
        let (w, h) = (frame.width as i32, frame.height as i32);
        if self.layer.as_ref().is_none_or(|l| l.width != w || l.height != h) {
            self.layer = Layer::new(w, h);
        }
        let Some(layer) = self.layer.as_ref() else { return false };
        unsafe {
            let row_bytes = w as usize * 4;
            for row in 0..h as usize {
                let src = &frame.pixels[row * frame.stride as usize..row * frame.stride as usize + row_bytes];
                std::ptr::copy_nonoverlapping(src.as_ptr(), layer.bits.add(row * row_bytes), row_bytes);
            }
            layer.present(self.win, x, y)
        }
    }

    fn show(&mut self) { unsafe { ShowWindow(self.win, SW_SHOWNOACTIVATE); } }
    fn hide(&mut self) { unsafe { ShowWindow(self.win, SW_HIDE); } }

    fn input_start(&mut self) -> bool { unsafe { self.start() } }
    fn input_stop(&mut self) -> bool { unsafe { self.stop(); !self.exiting } }

    fn read_input(&mut self) -> Option<Input> {
        let pressed = PRESSED.swap(0, Relaxed);
        let wheel = WHEEL.swap(0, Relaxed);
        let mut pt = POINT { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut pt) } == 0 { return None; }
        Some(Input { cursor: (pt.x, pt.y), buttons: BUTTONS.load(Relaxed), pressed, wheel })
    }

    fn volume_keys(&self) -> u8 {
        [VK_VOLUME_UP, VK_VOLUME_DOWN, VK_VOLUME_MUTE].iter().enumerate().fold(0u8, |mask, (i, &key)| {
            // 0x8000 当前按住，0x0001 自上次查询以来按过：两者都算「按下」，与原 volume_pressed 的 0x8001 判断一致。
            let down = unsafe { GetAsyncKeyState(key as i32) } as u16 & 0x8001 != 0;
            mask | ((down as u8) << i)
        })
    }

    fn busy_cursor(&self) -> bool { pointer::busy() }
    fn scale_factor(&self) -> f32 { self.scale }
    fn screen_bounds(&self, point: (i32, i32)) -> (i32, i32, i32, i32) { pointer::bounds(POINT { x: point.0, y: point.1 }) }

    fn register_hotkey(&mut self, hotkey: Hotkey) -> bool {
        let mut modifiers = MOD_NOREPEAT;
        if hotkey.ctrl { modifiers |= MOD_CONTROL; }
        if hotkey.alt { modifiers |= MOD_ALT; }
        if hotkey.shift { modifiers |= MOD_SHIFT; }
        if hotkey.cmd_or_win { modifiers |= MOD_WIN; }
        let ok = unsafe { RegisterHotKey(self.msgw, hotkey.id as i32, modifiers, hotkey.key.to_ascii_uppercase() as u32) } != 0;
        if ok { self.hotkeys.push(hotkey.id); }
        ok
    }

    fn set_tray_icon(&mut self, rgba: &[u8], width: u32, height: u32) { unsafe {
        let new = make_icon(rgba, width as usize, height as usize);
        if new != 0 {
            let prev = self.nid.hIcon;
            self.nid.hIcon = new;
            self.nid.uFlags |= NIF_ICON;
            Shell_NotifyIconW(NIM_MODIFY, &self.nid);
            if prev != 0 { DestroyIcon(prev); }
        }
    } }

    fn set_tray_tooltip(&mut self, text: &str) { unsafe {
        let tip: Vec<u16> = text.encode_utf16().take(127).collect();
        self.nid.szTip = [0; 128];
        self.nid.szTip[..tip.len()].copy_from_slice(&tip);
        self.nid.uFlags |= NIF_TIP;
        Shell_NotifyIconW(NIM_MODIFY, &self.nid);
    } }

    fn set_menu(&mut self, items: Vec<MenuItem>) { self.menu = items; }
    fn popup_menu(&mut self) { self.popup(); }

    fn notify(&mut self, title: &str, body: &str) {
        let title: Vec<u16> = title.encode_utf16().collect();
        let info: Vec<u16> = body.encode_utf16().collect();
        unsafe {
            let keep = self.nid.uFlags; self.nid.uFlags = NIF_INFO; self.nid.dwInfoFlags = NIIF_INFO;
            let (t, i) = (title.len().min(63), info.len().min(255));
            self.nid.szInfoTitle.fill(0); self.nid.szInfo.fill(0);
            self.nid.szInfoTitle[..t].copy_from_slice(&title[..t]); self.nid.szInfo[..i].copy_from_slice(&info[..i]);
            Shell_NotifyIconW(NIM_MODIFY, &self.nid);
            self.nid.uFlags = keep; self.nid.dwInfoFlags = 0;
        }
    }

    fn set_autostart(&mut self, on: bool) -> bool { unsafe { set_autostart(&self.exepath, on) } }
    fn try_get_setting(&self, key: &str, default: i32) -> std::io::Result<i32> { ini_try_get(&self.exepath, key, default) }
    fn set_setting(&mut self, key: &str, value: i32) { ini_set(&self.exepath, key, value); }

    fn supports_pointer_replace(&self) -> bool { true }
    fn pointer_replace(&mut self, on: bool) -> bool { self.pointer.set(on) }
    fn restore_default_pointers(&mut self) { unsafe { restore_default_cursors() } }
}

impl Drop for WinDesktop {
    fn drop(&mut self) {
        self.pointer.set(false);
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.nid);
            for id in &self.hotkeys { UnregisterHotKey(self.msgw, *id as i32); }
            if self.nid.hIcon != 0 { DestroyIcon(self.nid.hIcon); }
            DestroyWindow(self.win); DestroyWindow(self.msgw);
        }
    }
}

/// HKCU\…\Run 的 MeowFollow 值 = 带引号的 exe 路径。返回注册表是否可写；ini 由调用方按返回值写。
unsafe fn set_autostart(exe: &std::path::Path, on: bool) -> bool {
    let mut key: HKEY = 0;
    if RegOpenKeyExW(HKEY_CURRENT_USER, wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run").as_ptr(), 0, KEY_SET_VALUE, &mut key) != 0 { return false; }
    if on {
        use std::os::windows::ffi::OsStrExt;
        let mut val = vec![34];
        val.extend(exe.as_os_str().encode_wide());
        val.extend([34, 0]);
        RegSetValueExW(key, wide("MeowFollow").as_ptr(), 0, REG_SZ, val.as_ptr() as *const u8, (val.len() * 2) as u32);
    } else { RegDeleteValueW(key, wide("MeowFollow").as_ptr()); }
    RegCloseKey(key);
    true
}
unsafe fn restore_default_cursors() {
    let mut key: HKEY = 0;
    if RegOpenKeyExW(HKEY_CURRENT_USER, wide("Control Panel\\Cursors").as_ptr(), 0, KEY_SET_VALUE, &mut key) == 0 {
        let empty: [u16; 1] = [0];
        for n in ["Arrow", "Help", "AppStarting", "Wait", "Cross", "IBeam", "Nol", "SizeAll", "SizeNESW", "SizeNS", "SizeNWSE", "SizeWE", "Hand", "Pin", "Person", "Handwriting", ""] { RegSetValueExW(key, wide(n).as_ptr(), 0, REG_SZ, empty.as_ptr() as *const u8, 2); }
        for (n, v) in [("Scheme Source", 0u32), ("CursorBaseSize", 32u32)] { RegSetValueExW(key, wide(n).as_ptr(), 0, REG_DWORD, v.to_ne_bytes().as_ptr(), 4); }
        RegCloseKey(key);
    }
    let mut key: HKEY = 0;
    if RegOpenKeyExW(HKEY_CURRENT_USER, wide("Software\\Microsoft\\Accessibility").as_ptr(), 0, KEY_SET_VALUE, &mut key) == 0 {
        for (n, v) in [("CursorType", 0u32), ("CursorSize", 1u32)] { RegSetValueExW(key, wide(n).as_ptr(), 0, REG_DWORD, v.to_ne_bytes().as_ptr(), 4); }
        RegCloseKey(key);
    }
    SystemParametersInfoW(SPI_SETCURSORS, 0, null_mut(), SPIF_SENDCHANGE);
}

// 只缓存按钮边沿，避免短于一帧的点击丢失。不消费按键，不在回调内播放或绘制。
unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && lp != 0 && LIVE.load(Relaxed) {
        let msg = wp as u32;
        let data = ((* (lp as *const MSLLHOOKSTRUCT)).mouseData >> 16) as u16;
        let bit = match msg {
            WM_LBUTTONDOWN | WM_LBUTTONUP => 1,
            WM_RBUTTONDOWN | WM_RBUTTONUP => 2,
            WM_MBUTTONDOWN | WM_MBUTTONUP => 4,
            // 侧键不响应：并非所有鼠标都有，保持体验统一（小林 2026-12-26 定）
            WM_XBUTTONDOWN | WM_XBUTTONUP => 0,
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                WHEEL.store(data as i16 as i32, Relaxed);
                0
            }
            _ => 0,
        };
        if bit != 0 {
            if matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN) {
                BUTTONS.fetch_or(bit, Relaxed);
                PRESSED.fetch_or(bit, Relaxed);
            } else { BUTTONS.fetch_and(!bit, Relaxed); }
        }
    }
    CallNextHookEx(0, code, wp, lp)
}

/// 托盘猫头也使用同一套实时矢量五官：icon.rs 裁切缩放（数学与原 make_icon 相同），AND 掩码 + CreateIconIndirect 留在这里。
fn make_icon(frame: &[u8], frame_w: usize, _frame_h: usize) -> HICON { unsafe {
    let n = GetSystemMetrics(SM_CXSMICON).max(16) as usize;
    let (w, h) = (n, n);
    let hdc = CreateCompatibleDC(0);
    let mut bmi: BITMAPINFO = zeroed();
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32; bmi.bmiHeader.biWidth = w as i32; bmi.bmiHeader.biHeight = -(h as i32); bmi.bmiHeader.biPlanes = 1; bmi.bmiHeader.biBitCount = 32; bmi.bmiHeader.biCompression = BI_RGB as u32;
    let mut color_bits: *mut c_void = null_mut();
    let color = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut color_bits, 0, 0);
    if color == 0 || color_bits.is_null() { DeleteDC(hdc); return 0; }
    let out = std::slice::from_raw_parts_mut(color_bits as *mut u8, w * h * 4);
    let rgba = icon::crop(frame, frame_w, n);
    out.copy_from_slice(&icon::premultiplied_bgra(&rgba));
    let row = ((w + 31) / 32) * 4;
    let mut mask_topdown = vec![0xFFu8; row * h];
    for (i, p) in rgba.iter().enumerate() {
        if p[3] >= 128.0 { let (x, y) = (i % w, i / w); mask_topdown[y * row + x / 8] &= !(0x80 >> (x % 8)); }
    }
    let mut mask = vec![0xFFu8; row * h];
    for y in 0..h { mask[y * row..(y + 1) * row].copy_from_slice(&mask_topdown[(h - 1 - y) * row..(h - y) * row]); }
    let mask = CreateBitmap(w as i32, h as i32, 1, 1, mask.as_ptr() as *const c_void);
    let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
    let icon = CreateIconIndirect(&info);
    DeleteObject(mask);
    DeleteObject(color);
    DeleteDC(hdc);
    icon
} }

// ── 工厂 ────────────────────────────────────────────────────────────

/// 第二实例返回 None。守卫生命周期 = 进程生命周期。
pub struct InstanceGuard(HANDLE);

impl Drop for InstanceGuard {
    fn drop(&mut self) { unsafe { CloseHandle(self.0); } }
}

pub fn single_instance() -> Option<InstanceGuard> {
    unsafe {
        let lock = CreateMutexW(null(), 0, wide("Local\\MeowFollow.SingleInstance").as_ptr());
        if lock == 0 || GetLastError() == ERROR_ALREADY_EXISTS { return None; }
        Some(InstanceGuard(lock))
    }
}

/// 系统显示语言（i18n「跟随系统」）：GetUserDefaultUILanguage 的主语言是中文。
pub fn system_prefers_chinese() -> bool { unsafe { (GetUserDefaultUILanguage() & 0x3FF) == 0x04 } }

/// 现状 main() 的事：DPI 感知、两个窗口、托盘 NIM_ADD（NIF_ICON | NIF_MESSAGE | NIF_TIP 一次加齐，头像与提示由调用方传入）。
/// 托盘失败 → Err(TrayUnavailable)，调用方提示 warn_tray 后退出。
pub fn desktop(icon: &[u8], icon_width: u32, icon_height: u32, tip: &str) -> Result<Box<dyn Desktop>, InitError> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let Ok(exepath) = std::env::current_exe() else { return Err(InitError::Other("cannot resolve the executable path".into())) };
        let scale = (GetDpiForSystem() as f32 / 96.0).max(1.0);
        let hinst = GetModuleHandleW(null());
        let win = make_window(hinst, "MeowFollow", 1, 1);
        let msgw = make_msg_window(hinst, "MeowFollowTray");
        if win == 0 || msgw == 0 {
            if win != 0 { DestroyWindow(win); }
            if msgw != 0 { DestroyWindow(msgw); }
            return Err(InitError::Other("could not create the overlay window".into()));
        }
        WIN.store(win, Relaxed);
        MSGW.store(msgw, Relaxed);
        let hicon = make_icon(icon, icon_width as usize, icon_height as usize);
        let tip: Vec<u16> = tip.encode_utf16().take(127).collect();
        let mut nid: NOTIFYICONDATAW = zeroed();
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32; nid.hWnd = msgw; nid.uID = 1; nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP; nid.uCallbackMessage = WM_TRAY; nid.hIcon = hicon;
        nid.szTip[..tip.len()].copy_from_slice(&tip);
        if Shell_NotifyIconW(NIM_ADD, &nid) == 0 {
            if hicon != 0 { DestroyIcon(hicon); }
            DestroyWindow(win); DestroyWindow(msgw);
            return Err(InitError::TrayUnavailable);
        }
        Ok(Box::new(WinDesktop { exepath, win, msgw, nid, hook: 0, timer: 0, layer: None,
            pointer: pointer::Pointer::default(), scale, menu: Vec::new(), hotkeys: Vec::new(), exiting: false }))
    }
}

/// 任何线程可调：唤醒主线程消息循环去排空 platform::post() 的邮箱。
pub fn wake() {
    let msgw = MSGW.load(Relaxed);
    if msgw != 0 { unsafe { PostMessageW(msgw, WM_WAKE, 0, 0); } }
}

/// 警告弹窗：MessageBoxW(… | MB_ICONWARNING)，无属主（现状）。
pub fn alert(text: &str) {
    unsafe { MessageBoxW(0, wide(text).as_ptr(), wide(crate::i18n::app()).as_ptr(), MB_OK | MB_ICONWARNING); }
}

/// 确认弹窗：MB_OKCANCEL…== IDOK，属主是覆盖层窗口并先 SetForegroundWindow（现状 ID_RESTORE 分支）。
pub fn confirm(text: &str) -> bool {
    unsafe {
        let win = WIN.load(Relaxed);
        SetForegroundWindow(win);
        MessageBoxW(win, wide(text).as_ptr(), wide(crate::i18n::app()).as_ptr(), MB_OKCANCEL | MB_ICONWARNING | MB_SETFOREGROUND) == IDOK
    }
}

pub fn open_url(url: &str) {
    unsafe { ShellExecuteW(0, wide("open").as_ptr(), wide(url).as_ptr(), null(), null(), SW_SHOWNORMAL); }
}

/// WinHTTP 默认禁止 HTTPS 降级；非 200、超时、截断或超出预算均视为失败。
pub fn http_get(url: &str, limit: usize) -> Option<Vec<u8>> {
    let rest = url.strip_prefix("https://")?;
    let (host, path) = rest.split_once('/')?;
    let path = format!("/{path}");
    unsafe {
        let session = WinHttpOpen(wide("MeowFollow-update").as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0);
        if session == Default::default() { return None; }
        WinHttpSetTimeouts(session, 5000, 10000, 10000, 15000);
        let connect = WinHttpConnect(session, wide(host).as_ptr(), 443, 0);
        if connect == Default::default() { WinHttpCloseHandle(session); return None; }
        let request = WinHttpOpenRequest(connect, wide("GET").as_ptr(), wide(&path).as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), WINHTTP_FLAG_SECURE | WINHTTP_FLAG_REFRESH);
        let policy = if super::allow_redirects(url) {
            WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP
        } else {
            WINHTTP_OPTION_REDIRECT_POLICY_NEVER
        };
        let ok = request != Default::default()
            && WinHttpSetOption(request, WINHTTP_OPTION_REDIRECT_POLICY, (&policy as *const u32).cast(), size_of::<u32>() as u32) != 0
            && WinHttpSendRequest(request, std::ptr::null(), 0, std::ptr::null_mut(), 0, 0, 0) != 0
            && WinHttpReceiveResponse(request, std::ptr::null_mut()) != 0;
        let result = (|| {
            let mut status = 0u32;
            let mut size = size_of::<u32>() as u32;
            if !ok || WinHttpQueryHeaders(request, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(), (&mut status as *mut u32).cast(), &mut size, null_mut()) == 0 || status != 200 {
                return None;
            }
            let mut body = Vec::new();
            let mut buf = [0u8; 16384];
            let started = std::time::Instant::now();
            loop {
                let mut read = 0;
                if started.elapsed().as_secs() > 90 ||
                    WinHttpReadData(request, buf.as_mut_ptr().cast(), buf.len() as u32, &mut read) == 0 { return None; }
                if read == 0 { return Some(body); }
                if body.len() + read as usize > limit { return None; }
                body.extend_from_slice(&buf[..read as usize]);
            }
        })();
        if request != Default::default() { WinHttpCloseHandle(request); }
        WinHttpCloseHandle(connect); WinHttpCloseHandle(session);
        result
    }
}

// ── 声音：PlaySoundW（从 sound.rs 搬入）──────────────────────────────

// PlaySoundW 在 SND_MEMORY 模式下读取完整 RIFF，不访问磁盘，也不回退到系统提示音。
#[link(name = "winmm")]
extern "system" {
    fn PlaySoundW(data: *const u16, module: isize, flags: u32) -> i32;
}

#[derive(Default)]
pub struct Playback(Option<Vec<u8>>);

impl PcmSink for Playback {
    fn play(&mut self, pcm: &[i16], rate: u32) -> bool {
        const SND_ASYNC: u32 = 1;
        const SND_NODEFAULT: u32 = 2;
        const SND_MEMORY: u32 = 4;
        if !self.stop() {
            return false;
        }
        let flags = SND_ASYNC | SND_NODEFAULT | SND_MEMORY;
        let data = wave(pcm, rate);
        // SAFETY: data 由 wave 生成；移动 Vec 不移动其分配，成功时一直持有到同步停播。
        if unsafe { PlaySoundW(data.as_ptr().cast(), 0, flags) } != 0 {
            self.0 = Some(data);
            true
        } else { false }
    }

    fn stop(&mut self) -> bool {
        // SAFETY: NULL + 同步模式终止本进程的异步声音。失败时保留旧内存，下次重试。
        if self.0.is_some() && unsafe { PlaySoundW(std::ptr::null(), 0, 0) } == 0 {
            return false;
        }
        self.0 = None;
        true
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        if !self.stop() {
            // 驱动在退出时仍拒绝停止，宁可遗留最后一段内存也不能释放可能仍在读的地址。
            std::mem::forget(self.0.take());
        }
    }
}

/// 在合成线程调用。Windows 永远有 PlaySound，所以恒 Some。
pub fn pcm_sink() -> Option<Box<dyn PcmSink>> {
    Some(Box::new(Playback::default()))
}

pub fn wave(pcm: &[i16], rate: u32) -> Vec<u8> {
    let size = 2 * pcm.len() as u32;
    let mut data = Vec::with_capacity(44 + size as usize);
    data.extend(b"RIFF");
    data.extend((36 + size).to_le_bytes());
    data.extend(b"WAVEfmt ");
    data.extend(16u32.to_le_bytes());
    data.extend(1u16.to_le_bytes()); // PCM
    data.extend(1u16.to_le_bytes()); // mono
    data.extend(rate.to_le_bytes());
    data.extend((rate * 2).to_le_bytes());
    data.extend(2u16.to_le_bytes());
    data.extend(16u16.to_le_bytes());
    data.extend(b"data");
    data.extend(size.to_le_bytes());
    for x in pcm {
        data.extend(x.to_le_bytes());
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locked_ini_does_not_look_like_a_missing_coat() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("meow-locked-{}",std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let exe = dir.join("MeowFollow.exe");
        let ini = dir.join("MeowFollow.ini");
        assert_eq!(ini_try_get(&exe,"coat",0).unwrap(),0);
        std::fs::write(&ini,b"[cat]\r\ncoat=12\r\n").unwrap();
        let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&ini).unwrap();
        assert!(ini_try_get(&exe,"coat",0).is_err());
        drop(lock);
        assert_eq!(ini_try_get(&exe,"coat",0).unwrap(),12);
        assert_eq!(ini_try_get(&exe,"size",96).unwrap(),96);
        std::fs::remove_file(ini).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn portable_settings_follow_the_directory_and_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("喵随 portable {}",std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let ini = dir.join("MeowFollow.ini");
        let exe = dir.join("我的猫.exe");
        let data = b"[cat]\r\ncoat=8\r\nvolume=70\r\nsound=0\r\nupdatecheck=0\r\nsize=176\r\nlang=2\r\ncustom=58\r\n";
        std::fs::write(&ini, data).unwrap();
        for program in [exe, dir.join("MeowFollow.exe")] {
            for (key,value) in [("coat",8),("volume",70),("sound",0),("updatecheck",0),("size",176),("lang",2),("custom",58)] {
                assert_eq!(ini_get(&program,key,-1),value);
            }
        }
        assert_eq!(std::fs::read(&ini).unwrap(),data);
        std::fs::remove_file(ini).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn in_memory_wave_header_and_samples_agree() {
        let bytes = wave(&[0, 256, -2], 22050);
        let word = |i| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(word(4) as usize + 8, bytes.len());
        assert_eq!(&bytes[8..16], b"WAVEfmt ");
        assert_eq!(word(24), 22050);
        assert_eq!(word(28), 22050 * 2);
        assert_eq!(&bytes[36..40], b"data");
        assert_eq!(word(40), 6);
        assert_eq!(&bytes[44..], &[0, 0, 0, 1, 254, 255]);
    }

    #[test]
    fn hidden_transition_clears_input_latches() {
        BUTTONS.store(u32::MAX, Relaxed);
        PRESSED.store(u32::MAX, Relaxed);
        WHEEL.store(120, Relaxed);
        reset_latches();
        assert_eq!(BUTTONS.load(Relaxed), 0);
        assert_eq!(PRESSED.load(Relaxed), 0);
        assert_eq!(WHEEL.load(Relaxed), 0);
    }

    #[test]
    fn menu_snapshot_builds_like_the_old_show_menu() {
        // 无窗口线程也能建 HMENU：勾选、分隔、子菜单都应成功。
        let items = vec![
            MenuItem::Item { id: 1, label: "显示".into(), checked: true, enabled: true },
            MenuItem::Sub { label: "品种".into(), items: vec![MenuItem::Item { id: 40, label: "橘白".into(), checked: false, enabled: true }] },
            MenuItem::Separator,
            MenuItem::Item { id: 6, label: "退出".into(), checked: false, enabled: true },
        ];
        let menu = unsafe { build_menu(&items) };
        assert_ne!(menu, 0);
        assert_eq!(unsafe { GetMenuItemCount(menu) }, 4);
        unsafe { DestroyMenu(menu); }
    }
}
