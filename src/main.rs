//! 喵随 MeowFollow · 单文件猫咪指针。窗口和输入回调都在消息线程上。
#![windows_subsystem = "windows"]
mod behavior;
mod pointer;
mod sound;
mod canvas;
mod cat;
mod face;
mod rig;
mod i18n;
#[cfg(windows)]
mod update;

use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, Ordering::Relaxed};
use std::sync::OnceLock;
use std::time::Instant;

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::System::WindowsProgramming::{GetPrivateProfileStringW, WritePrivateProfileStringW};
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_NOREPEAT};
use windows_sys::Win32::UI::Shell::{ShellExecuteW, Shell_NotifyIconW, NOTIFYICONDATAW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_MODIFY, NIM_DELETE, NIF_INFO, NIIF_INFO};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static MOUSE: &[u8] = include_bytes!("../sprites/mouse.bin");
const SPR: i32 = 128;
const WM_TRAY: u32 = WM_APP + 1;
const WM_COAT: u32 = WM_APP + 2;
const ID_TOGGLE: usize = 1;
const ID_POINTER: usize = 2;
const ID_PAD: usize = 3;
const ID_AUTOSTART: usize = 4;
const ID_RESTORE: usize = 5;
const ID_QUIT: usize = 6;
const ID_SOUND: usize = 7;
const ID_UPDATE_CHECK: usize = 8;
const ID_UPDATE_AUTO: usize = 9;
const ID_SIZE0: usize = 10;
const ID_SPEED0: usize = 20;
const ID_VOL0: usize = 30;
const ID_COAT0: usize = 40;
const ID_LANG0: usize = 50;
static COAT: AtomicI32 = AtomicI32::new(0);
const SIZES: [i32; 5] = [64, 96, 128, 176, 224];
const VOLUMES: [i32; 4] = [20, 40, 70, 100];

static WIN: AtomicIsize = AtomicIsize::new(0);
static VISIBLE: AtomicBool = AtomicBool::new(true);
static REPLACE: AtomicBool = AtomicBool::new(true);
static SHOW_PAD: AtomicBool = AtomicBool::new(false);
static AUTOSTART: AtomicBool = AtomicBool::new(false);
static SOUND: AtomicBool = AtomicBool::new(true);
static VOLUME: AtomicI32 = AtomicI32::new(40);
static SIZE_PX: AtomicI32 = AtomicI32::new(96);
static SPEED: AtomicI32 = AtomicI32::new(1);
static BUTTONS: AtomicU32 = AtomicU32::new(0);
static PRESSED: AtomicU32 = AtomicU32::new(0);
static WHEEL: AtomicI32 = AtomicI32::new(0);
static PREVIEW: AtomicBool = AtomicBool::new(false);
static EXE: OnceLock<std::path::PathBuf> = OnceLock::new();
static EXITING: AtomicBool = AtomicBool::new(false);
thread_local! { static DESKTOP: RefCell<Option<Desktop>> = const { RefCell::new(None) }; }

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }
fn ini_path() -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    EXE.get().unwrap().with_file_name("MeowFollow.ini").as_os_str()
        .encode_wide().chain([0]).collect()
}
fn ini_get(key: &str, def: i32) -> i32 {
    unsafe { let mut buf = [0u16; 32]; GetPrivateProfileStringW(wide("cat").as_ptr(), wide(key).as_ptr(), wide(&def.to_string()).as_ptr(), buf.as_mut_ptr(), 32, ini_path().as_ptr());
        String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(32)]).parse().unwrap_or(def) }
}
fn ini_set(key: &str, val: i32) { unsafe { WritePrivateProfileStringW(wide("cat").as_ptr(), wide(key).as_ptr(), wide(&val.to_string()).as_ptr(), ini_path().as_ptr()); } }

// 仅尾巴上的可选按键指示器仍使用 SWAL。猫和托盘头像均为运行时矢量绘制。
struct Pad {
    data: Vec<&'static [u8]>,
    groups: [std::ops::Range<usize>; 8],
    w: usize,
    h: usize,
}

impl Pad {
    fn load() -> Self {
        assert_eq!(&MOUSE[..4], b"SWAL");
        let n = u32::from_le_bytes(MOUSE[4..8].try_into().unwrap()) as usize;
        let mut data = Vec::with_capacity(n);
        let mut groups = std::array::from_fn(|_| 0..0);
        let w = u16::from_le_bytes([MOUSE[9], MOUSE[10]]) as usize;
        let h = u16::from_le_bytes([MOUSE[11], MOUSE[12]]) as usize;
        let mut p = 8;
        for i in 0..n {
            let group = &mut groups[(MOUSE[p] - 100) as usize];
            if group.end == 0 { group.start = i; }
            assert!(group.end == 0 || group.end == i);
            group.end = i+1;
            p += 5;
            let end = p + w*h*4;
            data.push(&MOUSE[p..end]);
            p = end;
        }
        assert_eq!(p, MOUSE.len());
        assert!(groups.iter().all(|g| !g.is_empty()));
        Self { data, groups, w, h }
    }
}

struct Layer { hdc: HDC, bmp: HBITMAP, bits: *mut u8, size: i32, margin: i32 }
impl Drop for Layer {
    fn drop(&mut self) { unsafe { DeleteDC(self.hdc); DeleteObject(self.bmp); } }
}
impl Layer {
    fn new(size: i32) -> Option<Layer> { unsafe {
        // 额外留出尾坠摆动空间，图层原点不等于猫精灵原点。
        let margin = (size + 2) / 3;
        let w = size + 2 * margin;
        let h = w;
        let hdc = CreateCompatibleDC(0); let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32; bmi.bmiHeader.biWidth = w; bmi.bmiHeader.biHeight = -h; bmi.bmiHeader.biPlanes = 1; bmi.bmiHeader.biBitCount = 32; bmi.bmiHeader.biCompression = BI_RGB as u32;
        if hdc == 0 { return None; }
        let mut bits: *mut c_void = null_mut();
        let bmp = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, 0, 0);
        if bmp == 0 || bits.is_null() || SelectObject(hdc, bmp) == 0 {
            DeleteDC(hdc);
            if bmp != 0 { DeleteObject(bmp); }
            return None;
        }
        Some(Layer { hdc, bmp, bits: bits.cast(), size, margin })
    } }

    fn present(&self, hwnd: HWND, x: i32, y: i32) -> bool { unsafe {
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let extent = self.size + 2 * self.margin;
        let size = SIZE { cx: extent, cy: extent };
        let dst = POINT { x, y };
        let src = POINT { x: 0, y: 0 };
        UpdateLayeredWindow(hwnd, 0, &dst, &size, self.hdc, &src, 0, &blend, ULW_ALPHA) != 0
    } }
}


/// 矢量画布直接绘制到目标尺寸，转为 Windows 合成需要的预乘 BGRA。
fn blit(layer: &mut Layer, frame: &[u8], s: &rig::Skeleton,
        mouse: Option<(&[u8], f32)>, mouse_w: usize, mouse_h: usize) {
    let w = layer.size as usize;
    let margin = layer.margin as usize;
    let stride = w + 2 * margin;
    let scale = SPR as f32 / w as f32;
    let out = unsafe { std::slice::from_raw_parts_mut(layer.bits, stride * stride * 4) };
    out.fill(0);
    for (row, source) in frame.chunks_exact(w*4).enumerate() {
        let start = ((row + margin) * stride + margin) * 4;
        let dest = &mut out[start..start+w*4];
        for (pixel, rgba) in dest.chunks_exact_mut(4).zip(source.chunks_exact(4)) {
            let a = rgba[3] as u16;
            for c in 0..3 { pixel[c] = ((rgba[2-c] as u16*a+127)/255) as u8; }
            pixel[3] = rgba[3];
        }
    }
    if let Some((mf, swing)) = mouse {
        let ms = 0.36 / scale;
        let mw = mouse_w as f32 * ms; let mh = mouse_h as f32 * ms;
        let tip = s.tail[8];
        let hx = margin as f32 + tip.x/scale;
        let hy = margin as f32 + tip.y/scale;
        let (sin, cos) = swing.to_radians().sin_cos();
        // 鼠标顶点中心 = (hx, hy)；鼠标局部坐标：u ∈ [0,mw), v ∈ [0,mh)，顶点在 (mw/2, 0)
        let radius = mw.hypot(mh).ceil() as i32;
        for ly in (hy as i32 - radius).max(0)..(hy as i32 + radius).min(stride as i32) {
            for lx in (hx as i32 - radius).max(0)..(hx as i32 + radius).min(stride as i32) {
                let dx = lx as f32 + 0.5 - hx;
                let dy = ly as f32 + 0.5 - hy;
                let u = dx * cos + dy * sin + mw / 2.0;
                let v = -dx * sin + dy * cos;
                if u < -0.5 || v < -0.5 || u >= mw + 0.5 || v >= mh + 0.5 { continue; }
                // 迷你尺寸下挂件宽度只有约 12px；按覆盖面积采样，减少摆动时的闪边。
                let mut bgra = [0f32; 4];
                let n = (1.0 / ms).ceil().clamp(2., 5.) as i32;
                for j in 0..n {
                    for i in 0..n {
                        let off = |k| (k as f32 + 0.5) / n as f32 - 0.5;
                        let sx = (u + off(i)*cos + off(j)*sin) / ms;
                        let sy = (v - off(i)*sin + off(j)*cos) / ms;
                        if sx < 0. || sy < 0. || sx >= mouse_w as f32 || sy >= mouse_h as f32 { continue; }
                        let mi = (sy as usize * mouse_w + sx as usize) * 4;
                        let alpha = mf[mi + 3] as f32 / (n*n) as f32;
                        for c in 0..3 { bgra[c] += mf[mi + 2 - c] as f32 * (alpha / 255.); }
                        bgra[3] += alpha;
                    }
                }
                let o = (ly as usize * stride + lx as usize) * 4;
                if bgra[3] == 0. { continue; }
                let behind = cat::occluded(s, (lx as f32+0.5-margin as f32)*scale,
                                              (ly as f32+0.5-margin as f32)*scale, tip.z);
                let uncovered = 1. - out[o+3] as f32 / 255.;
                for c in 0..4 {
                    let dst = out[o+c] as f32;
                    let value = if behind {
                        dst + bgra[c] * uncovered
                    } else {
                        bgra[c] + dst * (1. - bgra[3]/255.)
                    };
                    out[o+c] = (value + 0.5) as u8;
                }
            }
        }
    }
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

// 只有窗口线程接触这些资源。每次显示使用独立的计时器 ID；KillTimer 不会清除已排队的 WM_TIMER。
struct Desktop {
    msgw: HWND,
    hook: HHOOK,
    timer: usize,
    shown: bool,
    pointer: pointer::Pointer,
    audio: sound::Audio,
}

fn reset_input_state() {
    BUTTONS.store(0, Relaxed);
    PRESSED.store(0, Relaxed);
    WHEEL.store(0, Relaxed);
    PREVIEW.store(false, Relaxed);
}

// 第一次查询只建立基线：忽略隐藏期间的低位历史，跨显隐按住的键需松开才能再次触发。
fn volume_pressed(down: &mut Option<bool>, keys: u16) -> bool {
    down.replace(keys & 0x8000 != 0) == Some(false) && keys & 0x8001 != 0
}

impl Desktop {
    unsafe fn start(&mut self) -> bool {
        reset_input_state();
        self.timer = self.timer.wrapping_add(1).max(1);
        self.hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), GetModuleHandleW(null()), 0);
        if self.hook == 0 { return false; }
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
        if !timer_ok || !hook_ok {
            // 不能确认已解绑时，禁止再次安装，交由线程退出释放系统资源。
            EXITING.store(true, Relaxed);
            VISIBLE.store(false, Relaxed);
            PostQuitMessage(1);
        }
    }

    unsafe fn stop(&mut self) {
        self.release(true);
        self.audio.stop();
        reset_input_state();
        self.shown = false;
        ShowWindow(WIN.load(Relaxed), SW_HIDE);
    }
}

fn current_frame(timer: usize) -> bool {
    VISIBLE.load(Relaxed) && DESKTOP.with(|d| d.borrow().as_ref()
        .is_some_and(|s| s.hook != 0 && s.timer == timer))
}

// ShowWindow、指针切换等可能同步重入。回调只改目标状态，最外层在每次系统调用后重新核对。
unsafe fn sync_desktop(painted: Option<usize>) {
    let warning = DESKTOP.with(|d| {
        let Ok(mut slot) = d.try_borrow_mut() else { return None };
        let Some(s) = slot.as_mut() else { return None };
        let mut warning = None;
        loop {
            let visible = VISIBLE.load(Relaxed);
            if visible && s.hook == 0 {
                if !s.start() {
                    VISIBLE.store(false, Relaxed);
                    warning = Some(i18n::warn_hook());
                }
            } else if !visible && s.hook != 0 {
                s.stop();
            } else if visible && !s.shown && painted == Some(s.timer) {
                // 先绘制新位置，再显示窗口和替换指针，避免闪回上一次的画面。
                s.shown = true;
                ShowWindow(WIN.load(Relaxed), SW_SHOWNOACTIVATE);
            } else {
                let enabled = visible && s.shown && REPLACE.load(Relaxed);
                if enabled == s.pointer.active() { break; }
                if !s.pointer.set(enabled) {
                    REPLACE.store(false, Relaxed);
                    warning = Some(i18n::warn_pointer());
                }
            }
        }
        warning
    });
    if EXITING.load(Relaxed) { return; }
    if let Some(text) = warning {
        MessageBoxW(0, wide(text).as_ptr(), wide(i18n::app()).as_ptr(), MB_OK | MB_ICONWARNING);
    }
}

unsafe fn quit() {
    EXITING.store(true, Relaxed);
    VISIBLE.store(false, Relaxed);
    sync_desktop(None);
    PostQuitMessage(0);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => {
            match wp { 1 => toggle_visible(), 2 => quit(), _ => {} }
            0
        }
        WM_TRAY => {
            match lp as u32 {
                WM_LBUTTONUP => toggle_visible(),
                WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
                _ => {}
            }
            0
        }
        WM_COMMAND => { handle_command(wp & 0xFFFF); 0 }
        WM_CLOSE | WM_DESTROY => { quit(); 0 }
        WM_ENDSESSION if wp != 0 => { quit(); 0 }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
unsafe fn toggle_visible() {
    if EXITING.load(Relaxed) { return; }
    VISIBLE.fetch_xor(true, Relaxed);
    sync_desktop(None);
}
unsafe fn sub_item(menu: HMENU, id: usize, text: &str, checked: bool) { AppendMenuW(menu, MF_STRING | if checked { MF_CHECKED } else { 0 }, id, wide(text).as_ptr()); }
unsafe fn show_menu(hwnd: HWND) {
    let menu = CreatePopupMenu();
    sub_item(menu, ID_TOGGLE, i18n::toggle(), VISIBLE.load(Relaxed));
    sub_item(menu, ID_POINTER, i18n::pointer(), REPLACE.load(Relaxed));
    let breeds = CreatePopupMenu();
    for (i, k) in cat::COATS.iter().enumerate() {
        sub_item(breeds, ID_COAT0+i, i18n::coat(i, k.name), COAT.load(Relaxed) == i as i32);
    }
    AppendMenuW(menu, MF_POPUP, breeds as usize, wide(i18n::breeds()).as_ptr());
    sub_item(menu, ID_PAD, i18n::pad(), SHOW_PAD.load(Relaxed));
    sub_item(menu, ID_SOUND, i18n::sound(), SOUND.load(Relaxed));
    let vm = CreatePopupMenu();
    for (i, &v) in VOLUMES.iter().enumerate() {
        sub_item(vm, ID_VOL0 + i, &format!("{v}%"), VOLUME.load(Relaxed) == v);
    }
    AppendMenuW(menu, MF_POPUP, vm as usize, wide(i18n::volume()).as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    let sm = CreatePopupMenu(); let sz = SIZE_PX.load(Relaxed);
    for (i, s) in SIZES.iter().enumerate() { sub_item(sm, ID_SIZE0 + i, i18n::size_name(i), *s == sz); }
    AppendMenuW(menu, MF_POPUP, sm as usize, wide(i18n::size()).as_ptr());
    let vm = CreatePopupMenu(); let sp = SPEED.load(Relaxed);
    for i in 0..3 { sub_item(vm, ID_SPEED0 + i, i18n::speed_name(i), i as i32 == sp); }
    AppendMenuW(menu, MF_POPUP, vm as usize, wide(i18n::speed()).as_ptr());
    let lm = CreatePopupMenu(); let lg = i18n::current();
    sub_item(lm, ID_LANG0, i18n::lang_auto(), lg == 0); sub_item(lm, ID_LANG0 + 1, "中文", lg == 1); sub_item(lm, ID_LANG0 + 2, "English", lg == 2);
    AppendMenuW(menu, MF_POPUP, lm as usize, wide(i18n::language()).as_ptr());
    #[cfg(windows)]
    { let label = match update::STATE.load(Relaxed) { update::LATEST => i18n::update_latest().to_string(), update::FAILED => i18n::update_failed().to_string(), update::NEW => update::VER.lock().ok().and_then(|g| g.clone()).map(|v| i18n::update_new_menu(&v)).unwrap_or_else(|| i18n::update_check().to_string()), _ => i18n::update_check().to_string() };
      sub_item(menu, ID_UPDATE_CHECK, &label, false); sub_item(menu, ID_UPDATE_AUTO, i18n::update_auto(), update::AUTO.load(Relaxed)); }
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING | if AUTOSTART.load(Relaxed) { MF_CHECKED } else { 0 }, ID_AUTOSTART, wide(i18n::autostart()).as_ptr());
    AppendMenuW(menu, MF_STRING, ID_RESTORE, wide(i18n::restore()).as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING, ID_QUIT, wide(i18n::quit()).as_ptr());
    let mut pt = POINT { x: 0, y: 0 }; GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    TrackPopupMenuEx(menu, TPM_LEFTALIGN | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, hwnd, null());
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(menu);
}
unsafe fn set_autostart(on: bool) {
    AUTOSTART.store(on, Relaxed); ini_set("autostart", on as i32);
    let mut key: HKEY = 0;
    if RegOpenKeyExW(HKEY_CURRENT_USER, wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run").as_ptr(), 0, KEY_SET_VALUE, &mut key) == 0 {
        if on {
            use std::os::windows::ffi::OsStrExt;
            let mut val = vec![34];
            val.extend(EXE.get().unwrap().as_os_str().encode_wide());
            val.extend([34, 0]);
            RegSetValueExW(key, wide("MeowFollow").as_ptr(), 0, REG_SZ, val.as_ptr() as *const u8, (val.len() * 2) as u32); }
        else { RegDeleteValueW(key, wide("MeowFollow").as_ptr()); }
        RegCloseKey(key);
    }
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
unsafe fn handle_command(id: usize) {
    match id {
        ID_TOGGLE => toggle_visible(),
        ID_POINTER => {
            REPLACE.fetch_xor(true, Relaxed);
            sync_desktop(None);
            ini_set("replace", REPLACE.load(Relaxed) as i32);
        }
        ID_SOUND => {
            let on = !SOUND.fetch_xor(true, Relaxed);
            ini_set("sound", on as i32);
            PREVIEW.store(on, Relaxed);
        }
        ID_PAD => { let v = !SHOW_PAD.load(Relaxed); SHOW_PAD.store(v, Relaxed); ini_set("mousepad", v as i32); }
        #[cfg(windows)]
        ID_UPDATE_AUTO => { let v = !update::AUTO.load(Relaxed); update::AUTO.store(v, Relaxed); ini_set("updatecheck", v as i32); }
        #[cfg(windows)]
        ID_UPDATE_CHECK => { if update::STATE.load(Relaxed) == update::NEW { ShellExecuteW(0, wide("open").as_ptr(), wide(update::RELEASE_URL).as_ptr(), null(), null(), SW_SHOWNORMAL); } else { update::spawn_check(); } }
        ID_AUTOSTART => set_autostart(!AUTOSTART.load(Relaxed)),
        ID_RESTORE => {
            let win = WIN.load(Relaxed);
            SetForegroundWindow(win);
            let text: Vec<u16> = i18n::restore_question().encode_utf16().chain(std::iter::once(0)).collect();
            let cap: Vec<u16> = i18n::app().encode_utf16().chain(std::iter::once(0)).collect();
            if MessageBoxW(win, text.as_ptr(), cap.as_ptr(), MB_OKCANCEL | MB_ICONWARNING | MB_SETFOREGROUND) == IDOK {
                REPLACE.store(false, Relaxed);
                ini_set("replace", 0);
                sync_desktop(None);
                restore_default_cursors();
            }
        }
        ID_QUIT => quit(),
        _ if (ID_SIZE0..ID_SIZE0 + SIZES.len()).contains(&id) => {
            let size = SIZES[id - ID_SIZE0];
            SIZE_PX.store(size, Relaxed);
            ini_set("size", size);
        }
        _ if (ID_LANG0..ID_LANG0 + 3).contains(&id) => { let l = (id - ID_LANG0) as i32; i18n::set(l); ini_set("lang", l); }
        _ if (ID_COAT0..ID_COAT0+cat::COATS.len()).contains(&id) => {
            let kind = (id-ID_COAT0) as i32;
            COAT.store(kind, Relaxed);
            ini_set("coat", kind);
            PostMessageW(WIN.load(Relaxed), WM_COAT, 0, 0);
        }
        _ if (ID_VOL0..ID_VOL0 + VOLUMES.len()).contains(&id) => {
            let volume = VOLUMES[id - ID_VOL0];
            VOLUME.store(volume, Relaxed);
            ini_set("volume", volume);
            PREVIEW.store(true, Relaxed);
        }
        _ if id >= ID_SPEED0 && id < ID_SPEED0 + 3 => { SPEED.store((id - ID_SPEED0) as i32, Relaxed); ini_set("speed", (id - ID_SPEED0) as i32); }
        _ => {}
    }
}

// 只缓存按钮边沿，避免短于一帧的点击丢失。不消费按键，不在回调内播放或绘制。
unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && lp != 0 && VISIBLE.load(Relaxed) {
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

/// 托盘猫头也使用同一套实时矢量五官。
fn make_icon(frame: &[u8]) -> HICON { unsafe {
    let n = GetSystemMetrics(SM_CXSMICON).max(16) as usize;
    let (w, h) = (n, n);
    let hdc = CreateCompatibleDC(0);
    let mut bmi: BITMAPINFO = zeroed();
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32; bmi.bmiHeader.biWidth = w as i32; bmi.bmiHeader.biHeight = -(h as i32); bmi.bmiHeader.biPlanes = 1; bmi.bmiHeader.biBitCount = 32; bmi.bmiHeader.biCompression = BI_RGB as u32;
    let mut color_bits: *mut c_void = null_mut();
    let color = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut color_bits, 0, 0);
    if color == 0 || color_bits.is_null() { DeleteDC(hdc); return 0; }
    let out = std::slice::from_raw_parts_mut(color_bits as *mut u8, w * h * 4);
    let spr = SPR as usize; let (cx0, cy0, cw) = (11.0f32, 12.0f32, 74.0f32);
    let row = ((w + 31) / 32) * 4;
    let mut mask_topdown = vec![0xFFu8; row * h];
    let px = |xx: usize, yy: usize, c: usize| -> f32 { frame[(yy * spr + xx) * 4 + c] as f32 };
    for y in 0..h { for x in 0..w {
        let sx = cx0 + (x as f32 + 0.5) / w as f32 * cw; let sy = cy0 + (y as f32 + 0.5) / h as f32 * cw;
        let x0 = (sx.floor() as usize).min(spr - 2); let y0 = (sy.floor() as usize).min(spr - 2);
        let fx = sx - x0 as f32; let fy = sy - y0 as f32;
        let mut rgba = [0f32; 4];
        for (xx, yy, wg) in [(x0, y0, (1.0 - fx) * (1.0 - fy)), (x0 + 1, y0, fx * (1.0 - fy)), (x0, y0 + 1, (1.0 - fx) * fy), (x0 + 1, y0 + 1, fx * fy)] { for c in 0..4 { rgba[c] += px(xx, yy, c) * wg; } }
        let o = (y * w + x) * 4;
        for c in 0..3 { out[o + c] = (rgba[2 - c] * rgba[3] / 255.0) as u8; }
        out[o + 3] = rgba[3] as u8;
        if rgba[3] >= 128.0 { mask_topdown[y * row + x / 8] &= !(0x80 >> (x % 8)); }
    } }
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

fn tray_icon(coat: &cat::Coat) -> HICON {
    let mut c = canvas::Canvas::new(SPR as usize);
    c.clear();
    face::draw(&mut c, (48.,49.), -1.4, 0., [0.,0.], 0., 0., 0, coat);
    make_icon(c.finish(coat.ink))
}

#[derive(Default)]
struct Pendant {
    last: Option<(i64, f32)>,
    swing: f32,
}

impl Pendant {
    fn angle(&mut self, t: i64, x: f32) -> f32 {
        if let Some((time, last)) = self.last.replace((t,x)) {
            let dt = (t-time).clamp(1,100) as f32;
            self.swing = (self.swing*(-dt/74.).exp() + (last-x).clamp(-8.,8.)*0.8).clamp(-17.,17.);
        }
        self.swing
    }
}

fn pad_state(buttons: u32, wheel: i32) -> u8 {
    if wheel > 0 { 106 } else if wheel < 0 { 107 }
    else if buttons == 0 { 100 } else { 101 + buttons.trailing_zeros() as u8 }
}

fn setting(key: &str, allowed: &[i32], default: i32) -> i32 {
    let value = ini_get(key, default);
    if allowed.contains(&value) { value } else { default }
}

unsafe fn run(win: HWND, msgw: HWND, nid: &mut NOTIFYICONDATAW) {
    let pad = Pad::load();
    let dpi = (GetDpiForSystem() as f32 / 96.0).max(1.0);
    let size_px = || (SIZE_PX.load(Relaxed) as f32 * dpi).round() as i32;
    let Some(mut layer) = Layer::new(size_px()) else { return };
    let mut cat_state = behavior::Behavior::new();
    let mut follow = pointer::Follow::default();
    let mut rig = rig::Rig::default();
    let mut canvas = canvas::Canvas::new(layer.size as usize);
    let mut pendant = Pendant::default();
    let mut kind = COAT.load(Relaxed);
    let mut last_paint = None;
    let mut last_state = u8::MAX;
    let mut last_yaw: f32 = 0.;
    let mut last_pad = None;
    let mut was_visible = false;
    let mut was_audible = false;
    let mut key_down = None;
    let mut wheel_end = 0;
    let mut wheel_dir = 0;
    let mut pad_since = 0;
    let mut pad_id = 100;
    let mut clock = Instant::now();
    let mut timer = 0;
    let mut msg: MSG = zeroed();
    DESKTOP.with(|d| d.replace(Some(Desktop {
        msgw, hook: 0, timer: 0, shown: false,
        pointer: pointer::Pointer::default(), audio: sound::Audio::new(),
    })));
    sync_desktop(None);
    let mut last_update_check = std::time::Instant::now();
    #[cfg(windows)]
    { update::TARGET.store(msgw as isize, Relaxed); if update::AUTO.load(Relaxed) { std::thread::spawn(|| { std::thread::sleep(std::time::Duration::from_secs(8)); update::spawn_check(); }); } }
    while GetMessageW(&mut msg, 0, 0, 0) > 0 {
        let tick = msg.message == WM_TIMER && msg.hwnd == msgw;
        let refresh_tray = msg.message == WM_COAT && msg.hwnd == win;
        #[cfg(windows)]
        let update_ready = msg.message == update::WM_UPDATE && msg.hwnd == msgw;
        #[cfg(not(windows))]
        let update_ready = false;
        if !tick && !refresh_tray && !update_ready {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            continue;
        }
        let selected = COAT.load(Relaxed);
        if selected != kind {
            kind = selected;
            let icon = tray_icon(cat::coat(kind));
            if icon != 0 {
                let prev = nid.hIcon;
                nid.hIcon = icon;
                Shell_NotifyIconW(NIM_MODIFY, nid);
                DestroyIcon(prev);
            }
            last_paint = None;
        }
#[cfg(windows)]
        if tick && update::AUTO.load(Relaxed) && last_update_check.elapsed().as_secs() > 86400 { last_update_check = std::time::Instant::now(); update::spawn_check(); }
        if update_ready {
            if update::STATE.load(Relaxed) == update::NEW {
                if let Some(v) = update::VER.lock().ok().and_then(|g| g.clone()) {
                    let title: Vec<u16> = i18n::update_title().encode_utf16().collect(); let info: Vec<u16> = i18n::update_new_tip(&v).encode_utf16().collect();
                    let keep = nid.uFlags; nid.uFlags = NIF_INFO; nid.dwInfoFlags = NIIF_INFO;
                    let (t, i) = (title.len().min(63), info.len().min(255));
                    nid.szInfoTitle[..t].copy_from_slice(&title[..t]); nid.szInfo[..i].copy_from_slice(&info[..i]);
                    Shell_NotifyIconW(NIM_MODIFY, nid);
                    nid.uFlags = keep; nid.dwInfoFlags = 0;
                }
            }
            continue;
        }
        if !tick || !current_frame(msg.wParam) { continue; }
        if timer != msg.wParam {
            timer = msg.wParam;
            clock = Instant::now();
            cat_state = behavior::Behavior::new();
            follow = pointer::Follow::default();
            rig = rig::Rig::default();
            pendant = Pendant::default();
            last_paint = None;
            last_state = u8::MAX;
            last_yaw = 0.;
            last_pad = None;
            was_visible = false;
            was_audible = false;
            key_down = None;
            wheel_end = 0;
            wheel_dir = 0;
            pad_since = 0;
            pad_id = 100;
        }
        let audible = SOUND.load(Relaxed);
        if !audible && was_audible {
            DESKTOP.with(|d| d.borrow_mut().as_mut().unwrap().audio.stop());
        }
        was_audible = audible;
        let pressed = PRESSED.swap(0, Relaxed);
        let wheel = WHEEL.swap(0, Relaxed);
        let preview = PREVIEW.swap(false, Relaxed);
        // 只查询三个音量键，既不拦截系统调音，也不读取其它键。
        let keys = [VK_VOLUME_UP, VK_VOLUME_DOWN, VK_VOLUME_MUTE]
            .iter().fold(0u16, |mask, &key| mask | GetAsyncKeyState(key as i32) as u16);
        let meow = volume_pressed(&mut key_down, keys) || preview;
        let mut pt = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut pt) == 0 { continue; }
        let t = clock.elapsed().as_millis() as i64;
        let buttons = BUTTONS.load(Relaxed);
        let size = size_px();
        let screen = pointer::bounds(pt);
        let (x, y) = follow.update((pt.x, pt.y), screen, size, SPEED.load(Relaxed), t);
        let (cx, cy) = follow.center();
        let tracking = behavior::Tracking {
            cursor: (pt.x as f32 / dpi, pt.y as f32 / dpi),
            center: (cx / dpi, cy / dpi),
            looking: follow.looking,
            circling: follow.circling(),
            bound: follow.bound_phase(t),
        };
        let pose = cat_state.tick(t, tracking, buttons, pressed, wheel, meow, pointer::busy());
        if let Some(cue) = pose.cue {
            if audible && current_frame(timer) {
                DESKTOP.with(|d| d.borrow_mut().as_mut().unwrap().audio.play(cue, VOLUME.load(Relaxed) as u8));
            }
        }
        if size != layer.size {
            let Some(new_layer) = Layer::new(size) else { break };
            layer = new_layer;
            canvas = canvas::Canvas::new(size as usize);
            last_paint = None;
        }
        if wheel != 0 { wheel_end = t + 350; wheel_dir = wheel; }
        let next_pad = pad_state(buttons, if t < wheel_end { wheel_dir } else { 0 });
        if next_pad != pad_id { pad_id = next_pad; pad_since = t; }
        let pad_idx = SHOW_PAD.load(Relaxed).then(|| {
            let frames = &pad.groups[(pad_id - 100) as usize];
            let n = ((t - pad_since) / if pad_id == 100 { 200 } else { 62 }) as usize;
            frames.start + if (101..=105).contains(&pad_id) { n.min(frames.len() - 1) } else { n % frames.len() }
        });
        let yaw = follow.yaw();
        let settled = matches!(pose.state, 0 | 8 | 11) && !follow.walking
            && (yaw-last_yaw).abs() < 0.001 && !follow.looking;
        // 睡眠和静坐仅需较低刷新率；新输入、换肤、转身和过渡不等下一拍。
        if settled && pose.state == last_state && last_pad == pad_idx
            && last_paint.is_some_and(|p| t-p < 31) { continue; }
        let mut s = rig.sample(t, pose.state, pose.phase, yaw);
        if pose.state == 8 {
            if let Some(phase) = follow.delight(t) { s.greet(phase); }
        }
        // 额外离地高度不参与跟随反馈，否则落地时会拉回指针、改变步态。
        let rise = (s.rise * size as f32 / SPR as f32).round() as i32;
        let room = y.saturating_sub(screen.1).max(0);
        let pos = (x - layer.margin, y - layer.margin - rise.min(room));
        let frame = cat::draw(&mut canvas, &s, pose.state, pose.phase, cat::coat(kind));
        let tip = s.tail[8];
        let angle = pendant.angle(t, tip.x);
        blit(&mut layer, frame, &s, pad_idx.map(|i| (pad.data[i], angle)), pad.w, pad.h);
        if !layer.present(win, pos.0, pos.1) { break; }
        last_paint = Some(t);
        last_state = pose.state;
        last_yaw = yaw;
        last_pad = pad_idx;
        if !was_visible && current_frame(timer) {
            sync_desktop(Some(timer));
            was_visible = true;
        }
    }
    quit();
    DESKTOP.with(|d| d.take());
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("--cursor-guard") => return pointer::guard(),
        Some("--help" | "-h") => {
            println!("{}", i18n::cli_help());
            return;
        }
        _ => {}
    }
    unsafe {
        let lock = CreateMutexW(null(), 0, wide("Local\\MeowFollow.SingleInstance").as_ptr());
        if lock == 0 || GetLastError() == ERROR_ALREADY_EXISTS { return; }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let Ok(path) = std::env::current_exe() else { return };
        let _ = EXE.set(path);
        SIZE_PX.store(setting("size", &SIZES, 96), Relaxed);
        SPEED.store(ini_get("speed", 1).clamp(0, 2), Relaxed);
        SHOW_PAD.store(ini_get("mousepad", 0) != 0, Relaxed);
        AUTOSTART.store(ini_get("autostart", 0) != 0, Relaxed);
        SOUND.store(ini_get("sound", 1) != 0, Relaxed);
        VOLUME.store(setting("volume", &VOLUMES, 40), Relaxed);
        REPLACE.store(ini_get("replace", 0) != 0, Relaxed); // 默认不替代指针：不盖用户自己的指针方案（小林 2026-12-26 定）
        i18n::init(ini_get("lang", 0));
    #[cfg(windows)]
    update::AUTO.store(ini_get("updatecheck", 1) != 0, Relaxed);
    COAT.store(cat::coat(ini_get("coat", 0)).kind as i32, Relaxed);
        let hinst = GetModuleHandleW(null());
        let win = make_window(hinst, "MeowFollow", 1, 1);
        let msgw = make_msg_window(hinst, "MeowFollowTray");
        if win == 0 || msgw == 0 { return; }
        WIN.store(win, Relaxed);
        let modifiers = MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT;
        RegisterHotKey(msgw, 1, modifiers, 'S' as u32);
        RegisterHotKey(msgw, 2, modifiers, 'Q' as u32);
        let hicon = tray_icon(cat::coat(COAT.load(Relaxed)));
        let mut nid: NOTIFYICONDATAW = zeroed();
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32; nid.hWnd = msgw; nid.uID = 1; nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP; nid.uCallbackMessage = WM_TRAY; nid.hIcon = hicon;
        let tip: Vec<u16> = i18n::app().encode_utf16().collect(); nid.szTip[..tip.len()].copy_from_slice(&tip);
        if Shell_NotifyIconW(NIM_ADD, &nid) != 0 {
            run(win, msgw, &mut nid);
        } else {
            MessageBoxW(0, wide(i18n::warn_tray()).as_ptr(), wide(i18n::app()).as_ptr(), MB_OK | MB_ICONWARNING);
        }
        Shell_NotifyIconW(NIM_DELETE, &nid);
        UnregisterHotKey(msgw, 1); UnregisterHotKey(msgw, 2);
        DestroyIcon(nid.hIcon);
        DestroyWindow(win); DestroyWindow(msgw);
        CloseHandle(lock);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_vector_coats_work_at_fractional_times_and_angles() {
        let mut c = canvas::Canvas::new(96);
        let mut hashes = std::collections::HashSet::new();
        assert_eq!(cat::coat(-1).kind, 0);
        assert_eq!(cat::coat(99).kind, 0);
        for (idx, k) in cat::COATS.iter().enumerate() {
            assert_eq!(k.kind as usize, idx);
            let mut pixels = Vec::new();
            for state in 0..=20 {
                let s = rig::Rig::default().sample(1037, state, 0.3721, 0.347);
                let image = cat::draw(&mut c, &s, state, 0.3721, k);
                assert_eq!(image.len(), 96*96*4);
                assert!(image.chunks_exact(4).filter(|p| p[3]>0).count() > 700);
                assert_eq!(image[3], 0);
                if state == 0 { pixels.extend_from_slice(image); }
            }
            assert!(hashes.insert(pixels), "duplicate coat: {}", k.name);
        }
    }

    #[test]
    fn sub_frame_and_sub_sector_inputs_change_the_actual_drawing() {
        let mut c = canvas::Canvas::new(128);
        let mut draw = |phase, yaw| {
            let s = rig::Rig::default().sample(1551, 9, phase, yaw);
            cat::draw(&mut c, &s, 9, phase, cat::coat(0)).to_vec()
        };
        let p = draw(0.251, 0.025);
        assert_ne!(p, draw(0.269, 0.025));
        assert_ne!(p, draw(0.251, 0.067));
    }

    #[test]
    fn indicator_groups_buttons_and_wheel_are_intact() {
        let pad = Pad::load();
        assert_eq!(pad_state(0, 0), 100);
        for i in 0..5 { assert_eq!(pad_state(1 << i, 0), 101 + i); }
        assert_eq!(pad_state(1, 120), 106);
        assert_eq!(pad_state(1, -120), 107);
        assert!(pad.data.iter().all(|p| p.len() == pad.w*pad.h*4));
    }

    #[test]
    fn projected_tail_cannot_cover_face_from_behind() {
        let pad = Pad::load();
        let s = rig::Rig::default().sample(0, 8, 0., -std::f32::consts::FRAC_PI_2);
        assert!(s.tail[8].z < s.head.z);
        for size in [64,96,128,224] {
            let mut layer = Layer::new(size).unwrap();
            let mut c = canvas::Canvas::new(size as usize);
            let frame = cat::draw(&mut c, &s, 8, 0., cat::coat(0));
            let snapshot = |l: &Layer| unsafe {
                let n = (l.size + 2*l.margin) as usize;
                std::slice::from_raw_parts(l.bits, n*n*4).to_vec()
            };
            blit(&mut layer, frame, &s, None, pad.w, pad.h);
            let a = snapshot(&layer);
            blit(&mut layer, frame, &s, Some((pad.data[0], 5.)), pad.w, pad.h);
            let b = snapshot(&layer);
            assert!(b.chunks_exact(4).all(|p| p[..3].iter().all(|&v| v <= p[3])));
            assert!(a.chunks_exact(4).zip(b.chunks_exact(4)).all(|(p,q)| p[3] < 255 || p == q));
        }
    }

    #[test]
    fn orbit_and_dash_do_not_hijack_clicks_or_trigger_shakes() {
        let mut b = behavior::Behavior::new();
        let mut f = pointer::Follow::default();
        let bounds = (0,0,3840,1080);
        f.update((420,400),bounds,96,1,0);
        let (x,y) = f.center();
        for i in 1..=91 {
            let a = std::f32::consts::TAU*i as f32 / 28.;
            let t = i*16;
            let point = if i<90 { ((x-43.*a.cos()) as i32,(y-43.*a.sin()) as i32) } else { (2300,400) };
            f.update(point,bounds,96,1,t);
            let tracking = behavior::Tracking { cursor: (point.0 as f32,point.1 as f32), center: f.center(),
                looking: f.looking, circling: f.circling(), bound: f.bound_phase(t) };
            let down = u32::from(i==91);
            let pose = b.tick(t,tracking,down,down,0,false,false);
            assert_eq!(pose.state, if i<90 {8} else if i==90 {20} else {2});
        }
    }

    #[test]
    fn resume_ignores_hidden_volume_history_and_held_keys() {
        let mut down = None;
        assert!(!volume_pressed(&mut down, 1));
        assert!(volume_pressed(&mut down, 1));
        down = None;
        assert!(!volume_pressed(&mut down, 0x8001));
        assert!(!volume_pressed(&mut down, 0x8000));
        assert!(!volume_pressed(&mut down, 0));
        assert!(volume_pressed(&mut down, 0x8000));
    }

    #[test]
    fn hidden_transition_clears_input_latches() {
        BUTTONS.store(u32::MAX, Relaxed);
        PRESSED.store(u32::MAX, Relaxed);
        WHEEL.store(120, Relaxed);
        PREVIEW.store(true, Relaxed);
        reset_input_state();
        assert_eq!(BUTTONS.load(Relaxed), 0);
        assert_eq!(PRESSED.load(Relaxed), 0);
        assert_eq!(WHEEL.load(Relaxed), 0);
        assert!(!PREVIEW.load(Relaxed));
    }
}
