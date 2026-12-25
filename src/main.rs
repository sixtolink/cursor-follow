// 喵随（SwallowFollow 0.2）：跟着鼠标跑的小黑猫 + 鼠标按键指示器。仅依赖 windows-sys；托盘菜单可设置；无配置文件以外的任何落盘。
#![windows_subsystem = "windows"]
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU32, Ordering};
use std::sync::OnceLock;
use std::thread;
use std::time::Instant;

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetModuleFileNameW};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::Sleep;
use windows_sys::Win32::System::WindowsProgramming::{GetPrivateProfileStringW, WritePrivateProfileStringW};
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_SHIFT };
use windows_sys::Win32::UI::Shell::{Shell_NotifyIconW, NOTIFYICONDATAW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static SPRITES: &[u8] = include_bytes!("../sprites/sprites.bin");
static MOUSE: &[u8] = include_bytes!("../sprites/mouse.bin");
const SPR: i32 = 128;
const FACE: (f32, f32) = (20.0, 52.0); // 猫脸（鼻子）在精灵中的位置
const STATE_FPS: [f32; 8] = [8.0, 16.0, 16.0, 10.0, 16.0, 10.0, 10.0, 8.0];
const WM_TRAY: u32 = WM_APP + 1;
const ID_TOGGLE: usize = 1; const ID_HIDE: usize = 2; const ID_PAD: usize = 3; const ID_AUTOSTART: usize = 4; const ID_RESTORE: usize = 5; const ID_QUIT: usize = 6;
const ID_SIZE0: usize = 10; const ID_SPEED0: usize = 20;
const SIZES: [i32; 4] = [96, 128, 176, 224];

static VISIBLE: AtomicBool = AtomicBool::new(true);
static QUIT: AtomicBool = AtomicBool::new(false);
static SHOW_PAD: AtomicBool = AtomicBool::new(true);
static SIZE_PX: AtomicI32 = AtomicI32::new(128);
static SPEED: AtomicI32 = AtomicI32::new(1);
static BUTTONS: AtomicU32 = AtomicU32::new(0);          // 1 L 2 R 4 M 8 X1 16 X2
static WHEEL: AtomicI32 = AtomicI32::new(0);            // >0 上滚 <0 下滚，存到期时间(ms)
static UNTIL: [AtomicI64; 8] = [const { AtomicI64::new(0) }; 8]; // 各行为到期时间
static START: OnceLock<Instant> = OnceLock::new();
static mut WIN: HWND = 0; static mut AUTOSTART: AtomicBool = AtomicBool::new(false);
static mut EXE: Vec<u16> = Vec::new();

fn now_ms() -> i64 { START.get_or_init(Instant::now).elapsed().as_millis() as i64 }
fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }
fn ini_path() -> Vec<u16> { unsafe { let mut v = EXE.clone(); while v.last() != Some(&0) && v.last() != Some(&92) { v.pop(); } v.extend("MeowFollow.ini".encode_utf16()); v.push(0); v } }
fn ini_get(key: &str, def: i32) -> i32 {
    unsafe { let mut buf = [0u16; 32]; GetPrivateProfileStringW(wide("cat").as_ptr(), wide(key).as_ptr(), wide(&def.to_string()).as_ptr(), buf.as_mut_ptr(), 32, ini_path().as_ptr());
        String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(32)]).parse().unwrap_or(def) }
}
fn ini_set(key: &str, val: i32) { unsafe { WritePrivateProfileStringW(wide("cat").as_ptr(), wide(key).as_ptr(), wide(&val.to_string()).as_ptr(), ini_path().as_ptr()); } }

struct Frames { state: Vec<u8>, data: Vec<&'static [u8]>, anchor: Vec<(u16, u16)>, w: usize, h: usize }
/// SWAL：每帧 state+w+h+RGBA；SWA2：每帧 state+w+h+尾巴锚点 ax,ay+RGBA。
fn parse() -> Frames { parse_of(SPRITES) }
fn parse_of(B: &'static [u8]) -> Frames {
    let v2 = &B[0..4] == b"SWA2";
    assert!(v2 || &B[0..4] == b"SWAL", "bad sprite magic");
    let n = u32::from_le_bytes(B[4..8].try_into().unwrap()) as usize;
    let mut p = 8; let mut state = Vec::new(); let mut data = Vec::new(); let mut anchor = Vec::new(); let mut fw = 0; let mut fh = 0;
    for _ in 0..n {
        let st = B[p]; let w = u16::from_le_bytes(B[p + 1..p + 3].try_into().unwrap()) as usize; let h = u16::from_le_bytes(B[p + 3..p + 5].try_into().unwrap()) as usize;
        p += 5;
        let (ax, ay) = if v2 { let x = u16::from_le_bytes(B[p..p + 2].try_into().unwrap()); let y = u16::from_le_bytes(B[p + 2..p + 4].try_into().unwrap()); p += 4; (x, y) } else { (w as u16 - 10, h as u16 / 2) };
        let len = w * h * 4; state.push(st); data.push(&B[p..p + len]); anchor.push((ax, ay)); p += len; fw = w; fh = h;
    }
    Frames { state, data, anchor, w: fw, h: fh }
}
struct Layer { hdc: HDC, bmp: HBITMAP, bits: *mut u8, w: i32, h: i32 }
unsafe impl Send for Layer {}
impl Layer {
    fn new(w: i32, h: i32) -> Layer { unsafe {
        let hdc = CreateCompatibleDC(0); let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32; bmi.bmiHeader.biWidth = w; bmi.bmiHeader.biHeight = -h; bmi.bmiHeader.biPlanes = 1; bmi.bmiHeader.biBitCount = 32; bmi.bmiHeader.biCompression = BI_RGB as u32;
        let mut bits: *mut c_void = null_mut(); let bmp = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, 0, 0); SelectObject(hdc, bmp);
        Layer { hdc, bmp, bits: bits as *mut u8, w, h } } }
    fn present(&self, hwnd: HWND, x: i32, y: i32) { unsafe {
        let screen = GetDC(0);
        let mut blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let mut size = SIZE { cx: self.w, cy: self.h }; let mut dst = POINT { x, y }; let mut src = POINT { x: 0, y: 0 };
        UpdateLayeredWindow(hwnd, screen, &mut dst, &mut size, self.hdc, &mut src, 0, &mut blend, ULW_ALPHA); ReleaseDC(0, screen); } }
    fn pixels(&self) -> &mut [u8] { unsafe { std::slice::from_raw_parts_mut(self.bits, (self.w * self.h * 4) as usize) } }
}
/// 猫帧（128×128）双线性缩放到图层；mirror=true 面向右；mouse=Some(帧, 摆角) 时把鼠标精灵挂在尾巴锚点上。
fn blit(layer: &Layer, frame: &[u8], anchor: (u16, u16), mirror: bool, mouse: Option<(&[u8], f32)>, mouse_w: usize, mouse_h: usize) {
    let (w, h) = (layer.w as usize, layer.h as usize); let scale = SPR as f32 / w as f32;
    let out = layer.pixels();
    let px = |x: usize, y: usize, c: usize| -> f32 { frame[(y * SPR as usize + x) * 4 + c] as f32 };
    for y in 0..h { let sy = ((y as f32 + 0.5) * scale - 0.5).clamp(0.0, (SPR - 1) as f32); let y0 = sy.floor() as usize; let y1 = (y0 + 1).min(SPR as usize - 1); let fy = sy - y0 as f32;
        for x in 0..w { let sx = ((x as f32 + 0.5) * scale - 0.5).clamp(0.0, (SPR - 1) as f32); let x0 = sx.floor() as usize; let x1 = (x0 + 1).min(SPR as usize - 1); let fx = sx - x0 as f32;
            let mut rgba = [0f32; 4];
            for (xx, yy, wg) in [(x0, y0, (1.0 - fx) * (1.0 - fy)), (x1, y0, fx * (1.0 - fy)), (x0, y1, (1.0 - fx) * fy), (x1, y1, fx * fy)] { for c in 0..4 { rgba[c] += px(xx, yy, c) * wg; } }
            let a = rgba[3] / 255.0; let xi = if mirror { w - 1 - x } else { x }; let o = (y * w + xi) * 4;
            out[o] = (rgba[2] * a) as u8; out[o + 1] = (rgba[1] * a) as u8; out[o + 2] = (rgba[0] * a) as u8; out[o + 3] = rgba[3] as u8; } }
    if let Some((mf, swing)) = mouse {
        // 挂点：锚点（猫坐标 → 图层坐标，镜像时 x 翻转）；鼠标顶点挂在锚点上，按摆角绕挂点旋转；鼠标缩到猫的 0.42 倍
        let ms = 0.42 * w as f32 / SPR as f32;
        let mw = mouse_w as f32 * ms; let mh = mouse_h as f32 * ms;
        let hx = if mirror { (SPR as f32 - anchor.0 as f32) } else { anchor.0 as f32 } * scale;
        let hy = anchor.1 as f32 * scale;
        let (sin, cos) = swing.to_radians().sin_cos();
        // 鼠标顶点中心 = (hx, hy)；鼠标局部坐标：u ∈ [0,mw), v ∈ [0,mh)，顶点在 (mw/2, 0)
        for ly in 0..layer.h { for lx in 0..layer.w {
            let dx = lx as f32 + 0.5 - hx; let dy = ly as f32 + 0.5 - hy;
            // 逆旋转
            let u = dx * cos + dy * sin + mw / 2.0; let v = -dx * sin + dy * cos;
            if u < 0.0 || v < 0.0 || u >= mw || v >= mh { continue; }
            let sx = (u / ms) as usize; let sy = (v / ms) as usize;
            let mi = (sy * mouse_w + sx) * 4; let ma = mf[mi + 3] as f32 / 255.0;
            if ma <= 0.0 { continue; }
            let o = ((ly * layer.w + lx) * 4) as usize;
            let da = out[o + 3] as f32 / 255.0; let oa = ma + da * (1.0 - ma);
            for (k, ch) in [(0usize, 2usize), (1, 1), (2, 0)] {
                let src = mf[mi + ch] as f32 / 255.0 * ma; let dst = out[o + k] as f32 / 255.0 * da * (1.0 - ma);
                out[o + k] = (255.0 * (src + dst) / oa) as u8;
            }
            out[o + 3] = (255.0 * oa) as u8;
        } }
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

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => { if wp == 1 { toggle_visible(); } else { QUIT.store(true, Ordering::Relaxed); } 0 }
        WM_TRAY => {
            match lp as u32 {
                WM_LBUTTONDBLCLK | WM_LBUTTONUP => { toggle_visible(); }
                WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
                _ => {}
            }
            0
        }
        WM_COMMAND => { handle_command(wp & 0xFFFF); 0 }
        WM_DESTROY => { PostQuitMessage(0); 0 }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
unsafe fn toggle_visible() {
    let v = !VISIBLE.load(Ordering::Relaxed); VISIBLE.store(v, Ordering::Relaxed);
    if !v { ShowWindow(WIN, SW_HIDE); } else { ShowWindow(WIN, SW_SHOWNOACTIVATE); }
}
unsafe fn sub_item(menu: HMENU, id: usize, text: &str, checked: bool) { AppendMenuW(menu, MF_STRING | if checked { MF_CHECKED } else { 0 }, id, wide(text).as_ptr()); }
unsafe fn show_menu(hwnd: HWND) {
    let menu = CreatePopupMenu();
    AppendMenuW(menu, MF_STRING | if VISIBLE.load(Ordering::Relaxed) { MF_CHECKED } else { 0 }, ID_TOGGLE, wide("显示小猫（Ctrl+Alt+Shift+S）").as_ptr());
    AppendMenuW(menu, MF_STRING | if SHOW_PAD.load(Ordering::Relaxed) { MF_CHECKED } else { 0 }, ID_PAD, wide("尾巴上的鼠标挂件（按键/滚轮会亮）").as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    let sm = CreatePopupMenu(); let sz = SIZE_PX.load(Ordering::Relaxed);
    for (i, s) in SIZES.iter().enumerate() { sub_item(sm, ID_SIZE0 + i, ["小", "中", "大", "特大"][i], *s == sz); }
    AppendMenuW(menu, MF_POPUP, sm as usize, wide("大小").as_ptr());
    let vm = CreatePopupMenu(); let sp = SPEED.load(Ordering::Relaxed);
    for (i, t) in ["慢", "中", "快"].iter().enumerate() { sub_item(vm, ID_SPEED0 + i, t, i as i32 == sp); }
    AppendMenuW(menu, MF_POPUP, vm as usize, wide("跟随速度").as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING | if AUTOSTART.load(Ordering::Relaxed) { MF_CHECKED } else { 0 }, ID_AUTOSTART, wide("开机自启").as_ptr());
    AppendMenuW(menu, MF_STRING, ID_RESTORE, wide("恢复 Windows 默认指针").as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING, ID_QUIT, wide("退出（Ctrl+Alt+Shift+Q）").as_ptr());
    let mut pt = POINT { x: 0, y: 0 }; GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    TrackPopupMenuEx(menu, TPM_LEFTALIGN | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, hwnd, null());
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(menu);
}
unsafe fn set_autostart(on: bool) {
    AUTOSTART.store(on, Ordering::Relaxed); ini_set("autostart", on as i32);
    let mut key: HKEY = 0;
    if RegOpenKeyExW(HKEY_CURRENT_USER, wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run").as_ptr(), 0, KEY_SET_VALUE, &mut key) == 0 {
        if on { let mut val: Vec<u16> = vec![34]; val.extend(EXE.iter().take_while(|&&c| c != 0)); val.push(34); val.push(0);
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
        ID_PAD => { let v = !SHOW_PAD.load(Ordering::Relaxed); SHOW_PAD.store(v, Ordering::Relaxed); ini_set("mousepad", v as i32); }
        ID_AUTOSTART => set_autostart(!AUTOSTART.load(Ordering::Relaxed)),
        ID_RESTORE => {
            SetForegroundWindow(WIN);
            let text: Vec<u16> = "把系统指针恢复为 Windows 默认？\n\n当前的指针方案会被替换（文件不会删除，可以重新装回）。".encode_utf16().chain(std::iter::once(0)).collect();
            let cap: Vec<u16> = "喵随".encode_utf16().chain(std::iter::once(0)).collect();
            if MessageBoxW(WIN, text.as_ptr(), cap.as_ptr(), MB_OKCANCEL | MB_ICONWARNING | MB_SETFOREGROUND) == IDOK { restore_default_cursors(); }
        }
        ID_QUIT => QUIT.store(true, Ordering::Relaxed),
        _ if id >= ID_SIZE0 && id < ID_SIZE0 + 4 => { SIZE_PX.store(SIZES[id - ID_SIZE0], Ordering::Relaxed); ini_set("size", SIZES[id - ID_SIZE0]); }
        _ if id >= ID_SPEED0 && id < ID_SPEED0 + 3 => { SPEED.store((id - ID_SPEED0) as i32, Ordering::Relaxed); ini_set("speed", (id - ID_SPEED0) as i32); }
        _ => {}
    }
}
unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let m = wp as u32; let t = now_ms(); let mut b = BUTTONS.load(Ordering::Relaxed);
        // 低级钩子：侧键编号与滚轮方向都在 MSLLHOOKSTRUCT.mouseData 的高 16 位
        let info = lp as *const MSLLHOOKSTRUCT;
        let mouse_data = if lp != 0 { (*info).mouseData } else { 0 };
        let x = (mouse_data >> 16) & 0xFFFF;
        match m {
            WM_LBUTTONDOWN => { b |= 1; UNTIL[2].store(t + 520, Ordering::Relaxed); } WM_LBUTTONUP => b &= !1,
            WM_RBUTTONDOWN => { b |= 2; UNTIL[3].store(t + 820, Ordering::Relaxed); } WM_RBUTTONUP => b &= !2,
            WM_MBUTTONDOWN => { b |= 4; UNTIL[4].store(t + 520, Ordering::Relaxed); } WM_MBUTTONUP => b &= !4,
            WM_XBUTTONDOWN => { let bit = if x == 1 { 8 } else { 16 }; b |= bit; UNTIL[if x == 1 { 6 } else { 7 }].store(t + 820, Ordering::Relaxed); }
            WM_XBUTTONUP => { b &= if x == 1 { !8 } else { !16 }; }
            WM_MOUSEWHEEL => { let delta = (mouse_data >> 16) as u16 as i16 as i32; WHEEL.store(if delta > 0 { (t + 350) as i32 } else { -((t + 350) as i32) }, Ordering::Relaxed); UNTIL[5].store(t + 400, Ordering::Relaxed); }
            _ => {}
        }
        BUTTONS.store(b, Ordering::Relaxed);
    }
    CallNextHookEx(0, code, wp, lp)
}

/// 从精灵帧裁出头像生成托盘图标（系统小图标尺寸）。
fn make_icon(frame: &[u8]) -> HICON { unsafe {
    let n = GetSystemMetrics(SM_CXSMICON).max(16) as usize;
    let (w, h) = (n, n);
    let hdc = CreateCompatibleDC(0);
    let mut bmi: BITMAPINFO = zeroed();
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32; bmi.bmiHeader.biWidth = w as i32; bmi.bmiHeader.biHeight = -(h as i32); bmi.bmiHeader.biPlanes = 1; bmi.bmiHeader.biBitCount = 32; bmi.bmiHeader.biCompression = BI_RGB as u32;
    let mut color_bits: *mut c_void = null_mut();
    let color = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut color_bits, 0, 0);
    let out = std::slice::from_raw_parts_mut(color_bits as *mut u8, w * h * 4);
    let spr = SPR as usize; let (cx0, cy0, cw) = (12.0f32, 4.0f32, 74.0f32);   // 头像裁切区（128 坐标）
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
        out[o] = rgba[2] as u8; out[o + 1] = rgba[1] as u8; out[o + 2] = rgba[0] as u8; out[o + 3] = rgba[3] as u8;
        if rgba[3] >= 128.0 { mask_topdown[y * row + x / 8] &= !(0x80 >> (x % 8)); }
    } }
    let mut mask = vec![0xFFu8; row * h];
    for y in 0..h { mask[y * row..(y + 1) * row].copy_from_slice(&mask_topdown[(h - 1 - y) * row..(h - y) * row]); }
    let mask = CreateBitmap(w as i32, h as i32, 1, 1, mask.as_ptr() as *const c_void);
    let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
    let icon = CreateIconIndirect(&info);
    DeleteDC(hdc);
    icon
} }

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--help" || a == "-h") { println!("喵随 MeowFollow 0.2\n  托盘菜单：显隐、鼠标按键指示器、大小、速度、开机自启、恢复默认指针、退出\n  Ctrl+Alt+Shift+S 显隐；Ctrl+Alt+Shift+Q 退出"); return; }
    let frames = parse();
    let mouse = parse_of(MOUSE);
    unsafe {
        START.get_or_init(Instant::now);
        let hinst = GetModuleHandleW(null());
        let mut exe = vec![0u16; 1024]; let n = GetModuleFileNameW(0, exe.as_mut_ptr(), 1024) as usize; exe.truncate(n); exe.push(0); EXE = exe;
        let dpi = (GetDpiForSystem() as f32 / 96.0).max(1.0);
        SIZE_PX.store(ini_get("size", 128), Ordering::Relaxed); SPEED.store(ini_get("speed", 1).clamp(0, 2), Ordering::Relaxed);
        SHOW_PAD.store(ini_get("mousepad", 1) != 0, Ordering::Relaxed); AUTOSTART.store(ini_get("autostart", 0) != 0, Ordering::Relaxed);
        let size0 = (SIZE_PX.load(Ordering::Relaxed) as f32 * dpi).round() as i32;
        let win = make_window(hinst, "MeowFollow", size0, size0);
        let msgw = make_msg_window(hinst, "MeowFollowTray");
        WIN = win;
        RegisterHotKey(msgw, 1, (MOD_CONTROL | MOD_ALT | MOD_SHIFT) as u32, 'S' as u32);
        RegisterHotKey(msgw, 2, (MOD_CONTROL | MOD_ALT | MOD_SHIFT) as u32, 'Q' as u32);
        let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hinst, 0);
        // 托盘图标（PNG 压缩 ICO，Vista+ 支持）
        let hicon = make_icon(frames.data[0]);
        let mut nid: NOTIFYICONDATAW = zeroed();
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32; nid.hWnd = msgw; nid.uID = 1; nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP; nid.uCallbackMessage = WM_TRAY; nid.hIcon = hicon;
        let tip: Vec<u16> = "喵随".encode_utf16().collect(); nid.szTip[..tip.len()].copy_from_slice(&tip);
        Shell_NotifyIconW(NIM_ADD, &nid);
                ShowWindow(win, SW_SHOWNOACTIVATE);
        let bird_layer = Layer::new(size0, size0);
        thread::spawn(move || {
            let fr = &frames; let dpi = dpi; let ms = &mouse;
            let mut pad_state = 100u8; let mut pad_frame = 0usize; let mut pad_at = Instant::now(); let mut pad_last: Option<(u8, usize)> = None;
            let mut layer = bird_layer; let mut cur_size = size0;
            let mut pos = (0f32, 0f32); let mut have = false;
            let mut facing_right = false; let mut state = 0u8; let mut frame = 0usize; let mut last_frame_at = Instant::now();
            let mut last_presented: Option<(usize, bool)> = None; let mut prev_anchor: f32 = fr.anchor[0].0 as f32;
            loop {
                if QUIT.load(Ordering::Relaxed) { break }
                let want = (SIZE_PX.load(Ordering::Relaxed) as f32 * dpi).round() as i32;
                if want != cur_size { cur_size = want; layer = Layer::new(want, want); last_presented = None; }
                let mut pt = POINT { x: 0, y: 0 }; GetCursorPos(&mut pt);
                let (px, py) = (pt.x as f32, pt.y as f32); let t = now_ms();
                if !have { pos = (px, py); have = true; }
                let dist = ((px - pos.0).powi(2) + (py - pos.1).powi(2)).sqrt(); let flying = dist > 48.0;
                let dx = px - pos.0; if dx.abs() > 10.0 { facing_right = dx > 0.0; }
                // 行为优先级：最近触发者优先；都没有则按移动/待机
                let mut new_state: u8 = if flying { 1 } else { 0 };
                let mut best = 0i64; for s in 2..8 { let u = UNTIL[s].load(Ordering::Relaxed); if u > t && u > best { best = u; new_state = s as u8; } }
                if new_state != state { state = new_state; frame = 0; last_frame_at = Instant::now(); }
                let count = fr.state.iter().filter(|s| **s == state).count();
                let mut interval = 1000.0 / STATE_FPS[state as usize]; if state == 1 { interval /= 1.0 + (dist / 400.0).min(1.5); }
                if last_frame_at.elapsed().as_secs_f32() * 1000.0 >= interval { frame += 1; last_frame_at = Instant::now(); if frame >= count { frame = if state >= 2 { count - 1 } else { 0 }; } }
                let scale = cur_size as f32 / SPR as f32;
                let (offx, offy) = if flying { (if facing_right { -44.0 } else { 44.0 }, 34.0) } else { (if facing_right { -34.0 } else { 34.0 }, 36.0) };
                let fx = if facing_right { SPR as f32 - FACE.0 } else { FACE.0 };
                let desired = (px + (offx - fx) * scale, py + (offy - FACE.1) * scale);
                let k = match (flying, SPEED.load(Ordering::Relaxed)) { (true, 0) => 0.12, (true, 2) => 0.34, (true, _) => 0.22, (false, 0) => 0.06, (false, 2) => 0.16, (false, _) => 0.10 };
                pos.0 += (desired.0 - pos.0) * k; pos.1 += (desired.1 - pos.1) * k;
                if VISIBLE.load(Ordering::Relaxed) {
                    let (x, y) = (pos.0.round() as i32, pos.1.round() as i32);
                    let idx = fr.state.iter().enumerate().filter(|(_, s)| **s == state).nth(frame).map(|(i, _)| i).unwrap_or(0);
                    // 鼠标挂件状态：滚轮 > 按键 > 空闲；按住停在末帧，空闲/滚轮循环
                    let wv = WHEEL.load(Ordering::Relaxed); let b = BUTTONS.load(Ordering::Relaxed);
                    let wheel_now: u8 = if wv > 0 && wv as i64 > t { 106 } else if wv < 0 && -(wv as i64) > t { 107 } else { 0 };
                    let ps: u8 = if wheel_now != 0 { wheel_now } else if b & 1 != 0 { 101 } else if b & 2 != 0 { 102 } else if b & 4 != 0 { 103 } else if b & 8 != 0 { 104 } else if b & 16 != 0 { 105 } else { 100 };
                    if ps != pad_state { pad_state = ps; pad_frame = 0; pad_at = Instant::now(); }
                    let pcnt = ms.state.iter().filter(|s| **s == pad_state).count();
                    let pfps = if pad_state == 100 { 5.0 } else { 16.0 };
                    if pad_at.elapsed().as_secs_f32() * 1000.0 >= 1000.0 / pfps { pad_frame += 1; pad_at = Instant::now(); if pad_frame >= pcnt { pad_frame = if pad_state >= 101 && pad_state <= 105 { pcnt - 1 } else { 0 }; } }
                    let midx = ms.state.iter().enumerate().filter(|(_, s)| **s == pad_state).nth(pad_frame).map(|(i, _)| i).unwrap_or(0);
                    // 摆角：由本帧与上一帧锚点的水平位移决定（尾巴往哪甩，挂件往反方向摆一点）
                    let an = fr.anchor[idx];
                    if last_presented != Some((frame, facing_right)) {
                        let dxa = an.0 as f32 - prev_anchor; let swing = (-dxa * 2.2).clamp(-28.0, 28.0);
                        blit(&layer, fr.data[idx], an, facing_right, if SHOW_PAD.load(Ordering::Relaxed) { Some((ms.data[midx], swing)) } else { None }, ms.w, ms.h);
                        layer.present(win, x, y); last_presented = Some((frame, facing_right)); prev_anchor = an.0 as f32; pad_last = Some((pad_state, pad_frame));
                    } else if pad_last != Some((pad_state, pad_frame)) && SHOW_PAD.load(Ordering::Relaxed) {
                        blit(&layer, fr.data[idx], an, facing_right, Some((ms.data[midx], 0.0)), ms.w, ms.h);
                        layer.present(win, x, y); pad_last = Some((pad_state, pad_frame));
                    } else { SetWindowPos(win, 0, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); }
                }
                Sleep(8);
            }
        });
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 { if QUIT.load(Ordering::Relaxed) { break } TranslateMessage(&msg); DispatchMessageW(&msg); }
        Shell_NotifyIconW(NIM_DELETE, &nid);
        UnregisterHotKey(msgw, 1); UnregisterHotKey(msgw, 2);
        if hook != 0 { UnhookWindowsHookEx(hook); }
        DestroyWindow(win); DestroyWindow(msgw);
    }
}
