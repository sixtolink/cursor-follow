//! 喵随 MeowFollow · 单文件猫咪指针。窗口和输入回调都在消息线程上。
#![windows_subsystem = "windows"]
mod behavior;
mod pointer;
mod sound;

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
use windows_sys::Win32::UI::Shell::{Shell_NotifyIconW, NOTIFYICONDATAW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static SPRITES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/cat.xpress"));
static ATLAS: OnceLock<Vec<u8>> = OnceLock::new();

fn unpack() -> Vec<u8> {
    use windows_sys::Win32::Storage::Compression::{
        CloseDecompressor, CreateDecompressor, Decompress, COMPRESS_ALGORITHM_XPRESS_HUFF,
    };
    let mut decoder = 0;
    let mut len = 0;
    unsafe {
        assert_ne!(CreateDecompressor(COMPRESS_ALGORITHM_XPRESS_HUFF, null(), &mut decoder), 0);
        Decompress(decoder, SPRITES.as_ptr().cast(), SPRITES.len(), null_mut(), 0, &mut len);
        assert!(len > 0);
        let mut bytes = vec![0u8; len];
        let ok = Decompress(decoder, SPRITES.as_ptr().cast(), SPRITES.len(), bytes.as_mut_ptr().cast(),
                            bytes.len(), &mut len);
        CloseDecompressor(decoder);
        assert_ne!(ok, 0);
        assert_eq!(bytes.len(), len);
        bytes
    }
}
static MOUSE: &[u8] = include_bytes!("../sprites/mouse.bin");
const SPR: i32 = 128;
const WM_TRAY: u32 = WM_APP + 1;
const ID_TOGGLE: usize = 1;
const ID_POINTER: usize = 2;
const ID_PAD: usize = 3;
const ID_AUTOSTART: usize = 4;
const ID_RESTORE: usize = 5;
const ID_QUIT: usize = 6;
const ID_SOUND: usize = 7;
const ID_SIZE0: usize = 10;
const ID_SPEED0: usize = 20;
const ID_VOL0: usize = 30;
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
thread_local! { static POINTER: RefCell<pointer::Pointer> = RefCell::default(); }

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

struct Frames { state: Vec<u8>, data: Vec<&'static [u8]>, anchor: Vec<(u16, u16)>, w: usize, h: usize }
/// SWAL：每帧 state+w+h+RGBA；SWA2：每帧 state+w+h+尾巴锚点 ax,ay+RGBA。
fn parse() -> Frames { parse_of(ATLAS.get_or_init(unpack)) }
fn parse_of(blob: &'static [u8]) -> Frames {
    let v2 = &blob[0..4] == b"SWA2";
    assert!(v2 || &blob[0..4] == b"SWAL", "bad sprite magic");
    let n = u32::from_le_bytes(blob[4..8].try_into().unwrap()) as usize;
    let mut p = 8; let mut state = Vec::new(); let mut data = Vec::new(); let mut anchor = Vec::new(); let mut fw = 0; let mut fh = 0;
    for _ in 0..n {
        let st = blob[p]; let w = u16::from_le_bytes(blob[p + 1..p + 3].try_into().unwrap()) as usize; let h = u16::from_le_bytes(blob[p + 3..p + 5].try_into().unwrap()) as usize;
        p += 5;
        let (ax, ay) = if v2 { let x = u16::from_le_bytes(blob[p..p + 2].try_into().unwrap()); let y = u16::from_le_bytes(blob[p + 2..p + 4].try_into().unwrap()); p += 4; (x, y) } else { (w as u16 - 10, h as u16 / 2) };
        let len = w * h * 4; state.push(st); data.push(&blob[p..p + len]); anchor.push((ax, ay)); p += len; fw = w; fh = h;
    }
    Frames { state, data, anchor, w: fw, h: fh }
}

impl Frames {
    fn ranges(&self) -> [std::ops::Range<usize>; 108] {
        let mut groups = std::array::from_fn(|_| 0..0);
        for (i, &state) in self.state.iter().enumerate() {
            let group = &mut groups[state as usize];
            if group.end == 0 { group.start = i; }
            assert!(group.end == 0 || group.end == i, "sprite group not contiguous");
            group.end = i + 1;
        }
        groups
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

/// 双线性缩放到预乘 BGRA 图层；挂件随尾尖移动，亮起的按键不随猫镜像。
fn blit(layer: &mut Layer, frame: &[u8], anchor: (u16, u16), mirror: bool, mouse: Option<(&[u8], f32)>, mouse_w: usize, mouse_h: usize) {
    let w = layer.size as usize;
    let h = w;
    let margin = layer.margin as usize;
    let stride = w + 2 * margin;
    let scale = SPR as f32 / w as f32;
    let out = unsafe { std::slice::from_raw_parts_mut(layer.bits, stride * stride * 4) };
    out.fill(0);
    // 先预乘再进行双线性插值，透明像素的底色不会透出灰边。
    for y in 0..h {
        let sy = ((y as f32 + 0.5) * scale - 0.5).clamp(0., (SPR - 1) as f32);
        let y0 = sy as usize;
        let y1 = (y0 + 1).min(SPR as usize - 1);
        let fy = sy.fract();
        for x in 0..w {
            let sx = ((x as f32 + 0.5) * scale - 0.5).clamp(0., (SPR - 1) as f32);
            let x0 = sx as usize;
            let x1 = (x0 + 1).min(SPR as usize - 1);
            let fx = sx.fract();
            let mut bgra = [0f32; 4];
            for (xx, yy, weight) in [(x0, y0, (1.-fx)*(1.-fy)), (x1, y0, fx*(1.-fy)),
                                     (x0, y1, (1.-fx)*fy), (x1, y1, fx*fy)] {
                let idx = (yy * SPR as usize + xx) * 4;
                let alpha = frame[idx + 3] as f32 * weight;
                for c in 0..3 { bgra[c] += frame[idx + 2 - c] as f32 * (alpha / 255.); }
                bgra[3] += alpha;
            }
            let xi = if mirror { w - 1 - x } else { x };
            let o = ((y + margin) * stride + xi + margin) * 4;
            out[o..o + 4].copy_from_slice(&bgra.map(|n| (n+0.5) as u8));
        }
    }
    if let Some((mf, swing)) = mouse {
        let ms = 0.36 / scale;
        let mw = mouse_w as f32 * ms; let mh = mouse_h as f32 * ms;
        let hx = margin as f32 + (if mirror { SPR as f32 - anchor.0 as f32 } else { anchor.0 as f32 }) / scale;
        let hy = margin as f32 + anchor.1 as f32 / scale;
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
                // 尾尖转到耳朵上方时，挂件应在身体背后：用目标透明度做反向合成。
                let behind = anchor.1 < 32 && (24..=104).contains(&anchor.0);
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

unsafe fn update_pointer() {
    let enabled = VISIBLE.load(Relaxed) && REPLACE.load(Relaxed);
    let success = POINTER.with(|p| p.borrow_mut().set(enabled));
    if !success {
        REPLACE.store(false, Relaxed);
        MessageBoxW(0, wide("无法切换猫咪指针，已停用替代模式。可在 Windows 鼠标设置中重新应用原指针方案。").as_ptr(),
                    wide("喵随").as_ptr(), MB_OK | MB_ICONWARNING);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => {
            match wp { 1 => toggle_visible(), 2 => PostQuitMessage(0), _ => {} }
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
        WM_CLOSE | WM_DESTROY => { PostQuitMessage(0); 0 }
        WM_ENDSESSION if wp != 0 => {
            POINTER.with(|p| { p.borrow_mut().set(false); });
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
unsafe fn toggle_visible() {
    let visible = !VISIBLE.fetch_xor(true, Relaxed);
    update_pointer();
    ShowWindow(WIN.load(Relaxed), if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
}
unsafe fn sub_item(menu: HMENU, id: usize, text: &str, checked: bool) { AppendMenuW(menu, MF_STRING | if checked { MF_CHECKED } else { 0 }, id, wide(text).as_ptr()); }
unsafe fn show_menu(hwnd: HWND) {
    let menu = CreatePopupMenu();
    sub_item(menu, ID_TOGGLE, "显示小猫（Ctrl+Alt+Shift+S）", VISIBLE.load(Relaxed));
    sub_item(menu, ID_POINTER, "用小猫替代普通指针", REPLACE.load(Relaxed));
    sub_item(menu, ID_PAD, "尾巴上的鼠标挂件", SHOW_PAD.load(Relaxed));
    sub_item(menu, ID_SOUND, "互动音效", SOUND.load(Relaxed));
    let vm = CreatePopupMenu();
    for (i, &v) in VOLUMES.iter().enumerate() {
        sub_item(vm, ID_VOL0 + i, &format!("{v}%"), VOLUME.load(Relaxed) == v);
    }
    AppendMenuW(menu, MF_POPUP, vm as usize, wide("音效音量").as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    let sm = CreatePopupMenu(); let sz = SIZE_PX.load(Relaxed);
    for (i, s) in SIZES.iter().enumerate() { sub_item(sm, ID_SIZE0 + i, ["迷你", "小", "中", "大", "特大"][i], *s == sz); }
    AppendMenuW(menu, MF_POPUP, sm as usize, wide("大小").as_ptr());
    let vm = CreatePopupMenu(); let sp = SPEED.load(Relaxed);
    for (i, t) in ["慢", "中", "快"].iter().enumerate() { sub_item(vm, ID_SPEED0 + i, t, i as i32 == sp); }
    AppendMenuW(menu, MF_POPUP, vm as usize, wide("跟随速度").as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING | if AUTOSTART.load(Relaxed) { MF_CHECKED } else { 0 }, ID_AUTOSTART, wide("开机自启").as_ptr());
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
            update_pointer();
            ini_set("replace", REPLACE.load(Relaxed) as i32);
        }
        ID_SOUND => {
            let on = !SOUND.fetch_xor(true, Relaxed);
            ini_set("sound", on as i32);
            PREVIEW.store(on, Relaxed);
        }
        ID_PAD => { let v = !SHOW_PAD.load(Relaxed); SHOW_PAD.store(v, Relaxed); ini_set("mousepad", v as i32); }
        ID_AUTOSTART => set_autostart(!AUTOSTART.load(Relaxed)),
        ID_RESTORE => {
            let win = WIN.load(Relaxed);
            SetForegroundWindow(win);
            let text: Vec<u16> = "把系统指针恢复为 Windows 默认？\n\n当前的指针方案会被替换（文件不会删除，可以重新装回）。".encode_utf16().chain(std::iter::once(0)).collect();
            let cap: Vec<u16> = "喵随".encode_utf16().chain(std::iter::once(0)).collect();
            if MessageBoxW(win, text.as_ptr(), cap.as_ptr(), MB_OKCANCEL | MB_ICONWARNING | MB_SETFOREGROUND) == IDOK {
                REPLACE.store(false, Relaxed);
                ini_set("replace", 0);
                update_pointer();
                restore_default_cursors();
            }
        }
        ID_QUIT => PostQuitMessage(0),
        _ if (ID_SIZE0..ID_SIZE0 + SIZES.len()).contains(&id) => {
            let size = SIZES[id - ID_SIZE0];
            SIZE_PX.store(size, Relaxed);
            ini_set("size", size);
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
    if code >= 0 && lp != 0 {
        let msg = wp as u32;
        let data = ((* (lp as *const MSLLHOOKSTRUCT)).mouseData >> 16) as u16;
        let bit = match msg {
            WM_LBUTTONDOWN | WM_LBUTTONUP => 1,
            WM_RBUTTONDOWN | WM_RBUTTONUP => 2,
            WM_MBUTTONDOWN | WM_MBUTTONUP => 4,
            WM_XBUTTONDOWN | WM_XBUTTONUP => if data == 1 { 8 } else { 16 },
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

/// 从精灵帧裁出头像生成托盘图标（系统小图标尺寸）。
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

// 站立时按方位直接寻址 Turn。坐下和起身共用一条可逆曲线，绝不混合两个轮廓。
#[derive(Default)]
struct Animator {
    last: Option<i64>,
    heading: i32,
    seated: f32,
    mirror: bool,
    previous: u8,
    anchor: Option<i32>,
    swing: f32,
}

impl Animator {
    fn pose(&mut self, t: i64, pose: &behavior::Pose, follow: &pointer::Follow) -> (u8, f32, bool) {
        let state = pose.state;
        let turn = follow.turn_index() as i32;
        let last = self.last.replace(t);
        let dt = (t - last.unwrap_or(t)).clamp(1, 48) as f32;
        if last.is_none() {
            self.heading = turn;
            self.mirror = (9..24).contains(&turn);
        }
        let prev = std::mem::replace(&mut self.previous, state);
        let target = if state == 0 || self.seated > 0.0 {
            if self.mirror { 16 } else { 0 }
        } else { turn };
        let delta = (target - self.heading + 16).rem_euclid(32) - 16;
        let step = (dt / 15.).round().max(1.) as i32;
        self.heading = (self.heading + delta.clamp(-step, step)).rem_euclid(32);
        let facing = (28, self.heading as f32 / 32., false);
        if matches!(state, 0 | 1 | 8 | 9 | 10) {
            if state == 0 && self.heading != target { return facing; }
            if state == 0 {
                self.seated = (self.seated + dt / 210.).min(1.);
                if self.seated < 1. { return (29, self.seated, self.mirror); }
            } else if self.seated > 0. {
                self.seated = (self.seated - dt / if state == 8 { 164. } else { 105. }).max(0.);
                return (29, self.seated, self.mirror);
            }
            if matches!(state, 1 | 8 | 9) {
                // 垂直朝向附近保留上一次侧身偏好，避免镜像来回闪烁。
                match self.heading {
                    0..=6 | 26..=31 => self.mirror = false,
                    10..=22 => self.mirror = true,
                    _ => {}
                }
                if state == 8 {
                    if self.heading != 0 && self.heading != 16 { return facing; }
                } else {
                    if delta.abs() > step || (follow.turning() && self.heading % 4 != 0) { return facing; }
                    let (walk, right) = pointer::directional(state, follow.direction);
                    return (walk, pose.phase, right);
                }
            }
        } else {
            // 点击不排队；用同侧的另一只爪镜像，左右键仍对应屏幕上的左右。
            self.seated = if matches!(state, 2..=6 | 13 | 16) { 1. } else { 0. };
            if state != prev { self.heading = if self.mirror { 16 } else { 0 }; }
        }
        let id = if self.mirror && matches!(state, 2 | 3) { 5 - state } else { state };
        (id, pose.phase, self.mirror)
    }

    fn swing(&mut self, x: i32) -> i32 {
        let dx = self.anchor.replace(x).unwrap_or(x) - x;
        self.swing = (self.swing * 0.81 + dx.clamp(-8, 8) as f32 * 0.85).clamp(-17., 17.);
        self.swing.round() as i32
    }
}


fn frame_at(range: &std::ops::Range<usize>, phase: f32) -> usize {
    range.start + ((phase * range.len() as f32) as usize).min(range.len() - 1)
}

fn pad_state(buttons: u32, wheel: i32) -> u8 {
    if wheel > 0 { 106 } else if wheel < 0 { 107 }
    else if buttons == 0 { 100 } else { 101 + buttons.trailing_zeros() as u8 }
}

fn setting(key: &str, allowed: &[i32], default: i32) -> i32 {
    let value = ini_get(key, default);
    if allowed.contains(&value) { value } else { default }
}

unsafe fn run(win: HWND, msgw: HWND, cat: Frames, pad: Frames) {
    let groups = cat.ranges();
    let pad_groups = pad.ranges();
    let dpi = (GetDpiForSystem() as f32 / 96.0).max(1.0);
    let size_px = || (SIZE_PX.load(Relaxed) as f32 * dpi).round() as i32;
    let Some(mut layer) = Layer::new(size_px()) else { return };
    let mut cat_state = behavior::Behavior::new();
    let mut audio = sound::Audio::new();
    let mut follow = pointer::Follow::default();
    let mut last_frame = None;
    let mut last_pos = None;
    let mut animation = Animator::default();
    let mut was_visible = false;
    let mut was_audible = false;
    let mut key_down = false;
    let mut wheel_end = 0;
    let mut wheel_dir = 0;
    let mut pad_since = 0;
    let mut pad_id = 100;
    let clock = Instant::now();
    let mut msg: MSG = zeroed();
    if SetTimer(msgw, 1, 15, None) == 0 { return; }
    while GetMessageW(&mut msg, 0, 0, 0) > 0 {
        if msg.message != WM_TIMER || msg.hwnd != msgw {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            continue;
        }
        let visible = VISIBLE.load(Relaxed);
        let audible = visible && SOUND.load(Relaxed);
        if !audible && was_audible { audio.stop(); }
        was_audible = audible;
        let pressed = PRESSED.swap(0, Relaxed);
        let wheel = WHEEL.swap(0, Relaxed);
        let preview = PREVIEW.swap(false, Relaxed);
        // 只查询三个音量键，既不拦截系统调音，也不读取其它键。
        let keys = [VK_VOLUME_UP, VK_VOLUME_DOWN, VK_VOLUME_MUTE]
            .iter().fold(0u16, |mask, &key| mask | GetAsyncKeyState(key as i32) as u16);
        let meow = preview || (keys & 0x8001 != 0 && !key_down);
        key_down = keys & 0x8000 != 0;
        if !visible {
            if was_visible {
                cat_state = behavior::Behavior::new();
                follow = pointer::Follow::default();
                last_frame = None;
                animation = Animator::default();
                was_visible = false;
            }
            continue;
        }
        let mut pt = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut pt) == 0 { continue; }
        let t = clock.elapsed().as_millis() as i64;
        let buttons = BUTTONS.load(Relaxed);
        let size = size_px();
        let (x, y) = follow.update((pt.x, pt.y), pointer::bounds(pt), size, SPEED.load(Relaxed), t);
        let (cx, cy) = follow.center();
        let tracking = behavior::Tracking {
            cursor: (pt.x as f32 / dpi, pt.y as f32 / dpi),
            center: (cx / dpi, cy / dpi),
            looking: follow.looking,
        };
        let pose = cat_state.tick(t, tracking, buttons, pressed, wheel, meow, pointer::busy());
        if let Some(cue) = pose.cue {
            if audible { audio.play(cue, VOLUME.load(Relaxed) as u8); }
        }
        if size != layer.size {
            let Some(new_layer) = Layer::new(size) else { break };
            layer = new_layer;
            last_frame = None;
        }
        let pos = (x - layer.margin, y - layer.margin);
        let (state, phase, mirror) = animation.pose(t, &pose, &follow);
        let idx = frame_at(&groups[state as usize], phase);
        if wheel != 0 { wheel_end = t + 350; wheel_dir = wheel; }
        let next_pad = pad_state(buttons, if t < wheel_end { wheel_dir } else { 0 });
        if next_pad != pad_id { pad_id = next_pad; pad_since = t; }
        let pad_idx = SHOW_PAD.load(Relaxed).then(|| {
            let frames = &pad_groups[pad_id as usize];
            let n = ((t - pad_since) / if pad_id == 100 { 200 } else { 62 }) as usize;
            frames.start + if (101..=105).contains(&pad_id) { n.min(frames.len() - 1) } else { n % frames.len() }
        });
        let anchor = cat.anchor[idx];
        let ax = if mirror { SPR - anchor.0 as i32 } else { anchor.0 as i32 };
        let swing = if pad_idx.is_some() { animation.swing(ax) } else { 0 };
        let key = (idx, mirror, pad_idx, swing);
        if last_frame != Some(key) {
            blit(&mut layer, cat.data[idx], anchor, mirror, pad_idx.map(|j| (pad.data[j], swing as f32)), pad.w, pad.h);
            if !layer.present(win, pos.0, pos.1) { break; }
            last_frame = Some(key);
        } else if last_pos != Some(pos) {
            SetWindowPos(win, 0, pos.0, pos.1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        last_pos = Some(pos);
        if !was_visible {
            ShowWindow(win, SW_SHOWNOACTIVATE);
            update_pointer();
            was_visible = true;
        }
    }
    KillTimer(msgw, 1);
    POINTER.with(|p| { p.borrow_mut().set(false); });
    audio.stop();
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("--cursor-guard") => return pointer::guard(),
        Some("--help" | "-h") => {
            println!("喵随 MeowFollow 0.4 · 右键托盘设置猫咪指针与音效，Ctrl+Alt+Shift+S 显隐，Ctrl+Alt+Shift+Q 退出");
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
        REPLACE.store(ini_get("replace", 1) != 0, Relaxed);
        let frames = parse();
        let mouse = parse_of(MOUSE);
        let hinst = GetModuleHandleW(null());
        let win = make_window(hinst, "MeowFollow", 1, 1);
        let msgw = make_msg_window(hinst, "MeowFollowTray");
        if win == 0 || msgw == 0 { return; }
        WIN.store(win, Relaxed);
        let modifiers = MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT;
        RegisterHotKey(msgw, 1, modifiers, 'S' as u32);
        RegisterHotKey(msgw, 2, modifiers, 'Q' as u32);
        let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hinst, 0);
        let hicon = make_icon(frames.data[0]);
        let mut nid: NOTIFYICONDATAW = zeroed();
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32; nid.hWnd = msgw; nid.uID = 1; nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP; nid.uCallbackMessage = WM_TRAY; nid.hIcon = hicon;
        let tip: Vec<u16> = "喵随".encode_utf16().collect(); nid.szTip[..tip.len()].copy_from_slice(&tip);
        if Shell_NotifyIconW(NIM_ADD, &nid) != 0 && hook != 0 {
            run(win, msgw, frames, mouse);
        } else {
            MessageBoxW(0, wide("托盘或鼠标事件不可用，未替代指针。").as_ptr(), wide("喵随").as_ptr(), MB_OK | MB_ICONWARNING);
        }
        Shell_NotifyIconW(NIM_DELETE, &nid);
        UnregisterHotKey(msgw, 1); UnregisterHotKey(msgw, 2);
        if hook != 0 { UnhookWindowsHookEx(hook); }
        DestroyIcon(hicon);
        DestroyWindow(win); DestroyWindow(msgw);
        CloseHandle(lock);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_and_indicator_has_usable_frames() {
        for (frames, ids) in [(parse(), 0..30), (parse_of(MOUSE), 100..108)] {
            let ranges = frames.ranges();
            for id in ids {
                let r = &ranges[id];
                assert!(!r.is_empty(), "missing sprite group {id}");
                assert_eq!(frame_at(r, 0.0), r.start);
                assert_eq!(frame_at(r, 1.0), r.end - 1);
                for i in r.clone() {
                    assert_eq!(frames.data[i].len(), frames.w * frames.h * 4);
                    let (x, y) = frames.anchor[i];
                    assert!((x as usize) < frames.w && (y as usize) < frames.h);
                    assert!(frames.data[i].chunks_exact(4).any(|p| p[3] != 0));
                }
            }
        }
    }

    #[test]
    fn pad_maps_all_buttons_and_wheel_priority() {
        assert_eq!(pad_state(0, 0), 100);
        for i in 0..5 { assert_eq!(pad_state(1 << i, 0), 101 + i); }
        assert_eq!(pad_state(1, 120), 106);
        assert_eq!(pad_state(1, -120), 107);
    }

    #[test]
    fn transparent_layer_resizes_with_premultiplied_colors() {
        let cat = parse();
        let mouse = parse_of(MOUSE);
        for size in [64, 96, 128, 224] {
            let mut layer = Layer::new(size).unwrap();
            for mirror in [false, true] {
                blit(&mut layer, cat.data[0], cat.anchor[0], mirror, Some((mouse.data[0], 20.)), mouse.w, mouse.h);
                let side = (size + 2 * layer.margin) as usize;
                let pixels = unsafe { std::slice::from_raw_parts(layer.bits, side * side * 4) };
                assert!(pixels.chunks_exact(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
                assert!(pixels.chunks_exact(4).any(|p| p[3] == 255));
            }
        }
    }

    #[test]
    fn dense_turn_and_settle_match_their_endpoints() {
        assert_eq!(ATLAS.get_or_init(unpack).as_slice(), include_bytes!("../sprites/sprites.bin").as_slice());
        let cat = parse();
        let groups = cat.ranges();
        assert_eq!(groups[28].len(), 32);
        assert!(groups[29].len() >= 10);
        for state in [1, 9, 20, 21, 22, 23, 24, 25, 26, 27] { assert!(groups[state].len() >= 20); }
        let same = |a: usize, b: usize| cat.data[a] == cat.data[b] && cat.anchor[a] == cat.anchor[b];
        assert!(same(groups[28].start, groups[8].start));
        assert!(same(groups[29].start, groups[8].start));
        assert!(same(groups[29].end - 1, groups[0].start));
    }

    #[test]
    fn turns_take_the_short_arc_and_sitting_is_reversible() {
        let mut follow = pointer::Follow::default();
        let mut animator = Animator::default();
        let mut pose = behavior::Pose { state: 8, phase: 0., cue: None };
        let screen = (0, 0, 1920, 1080);
        let (x, y) = follow.update((600, 400), screen, 64, 1, 0);
        animator.pose(0, &pose, &follow);
        let mut seen = Vec::new();
        for i in 1..=32 {
            assert_eq!((x, y), follow.update((x+60, y+32), screen, 64, 1, i*16));
            let prev = animator.heading;
            let (st, _, _) = animator.pose(i*16, &pose, &follow);
            assert!((animator.heading - prev + 16).rem_euclid(32).abs_diff(16) <= 1);
            if st == 28 { seen.push(animator.heading); }
        }
        seen.dedup();
        assert!(seen.len() >= 12);
        assert!(animator.mirror);
        pose.state = 0;
        for i in 33..=39 { assert_eq!(animator.pose(i*16, &pose, &follow).0, 29); }
        let before = animator.seated;
        pose.state = 8;
        assert_eq!(animator.pose(640, &pose, &follow).0, 29);
        assert!(animator.seated < before);
        pose.state = 2;
        assert_eq!(animator.pose(656, &pose, &follow), (3, 0.0, true));
    }

    #[test]
    fn pendant_behind_the_head_cannot_paint_over_the_face() {
        let cat = parse();
        let pad = parse_of(MOUSE);
        let idx = cat.ranges()[28].start + 24;
        let mut layer = Layer::new(64).unwrap();
        let pixels = |l: &Layer| unsafe {
            let n = (l.size + 2*l.margin) as usize;
            std::slice::from_raw_parts(l.bits, n*n*4).to_vec()
        };
        blit(&mut layer, cat.data[idx], cat.anchor[idx], false, None, pad.w, pad.h);
        let plain = pixels(&layer);
        blit(&mut layer, cat.data[idx], cat.anchor[idx], false, Some((pad.data[0], 5.)), pad.w, pad.h);
        let decorated = pixels(&layer);
        let changed = plain.chunks_exact(4).zip(decorated.chunks_exact(4))
            .filter(|(a,b)| a[3] == 255 && a != b).count();
        assert_eq!(changed, 0);
    }
}
