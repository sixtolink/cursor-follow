// 燕随：一只跟着鼠标飞的国风燕子。仅依赖 windows-sys；无托盘、无配置、无常驻服务。
#![windows_subsystem = "windows"]
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::OnceLock;
use std::thread;
use std::time::Instant;
use windows_sys::core::PCWSTR;
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::Sleep;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_SHIFT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static SPRITES: &[u8] = include_bytes!("../sprites/sprites.bin");
const SPR: usize = 128;
const BEAK: (f32, f32) = (4.0, 28.0);
const STATE_FPS: [f32; 4] = [10.0, 24.0, 20.0, 20.0];
static VISIBLE: AtomicBool = AtomicBool::new(true);
static QUIT: AtomicBool = AtomicBool::new(false);
static PECK: AtomicI64 = AtomicI64::new(0);
static FLICK: AtomicI64 = AtomicI64::new(0);
static START: OnceLock<Instant> = OnceLock::new();
static mut BIRD: HWND = 0;
static mut DOT: HWND = 0;
fn now_ms() -> i64 { START.get_or_init(Instant::now).elapsed().as_millis() as i64 }

struct Frames { state: Vec<u8>, data: Vec<&'static [u8]> }
fn parse() -> Frames {
    assert_eq!(&SPRITES[0..4], b"SWAL");
    let n = u32::from_le_bytes(SPRITES[4..8].try_into().unwrap()) as usize;
    let mut p = 8; let mut state = Vec::new(); let mut data = Vec::new();
    for _ in 0..n {
        let st = SPRITES[p]; let w = u16::from_le_bytes(SPRITES[p + 1..p + 3].try_into().unwrap()) as usize;
        let h = u16::from_le_bytes(SPRITES[p + 3..p + 5].try_into().unwrap()) as usize;
        p += 5; let len = w * h * 4; state.push(st); data.push(&SPRITES[p..p + len]); p += len;
    }
    Frames { state, data }
}

struct Layer { hdc: HDC, bmp: HBITMAP, bits: *mut u8, w: i32, h: i32 }
// 图层只在渲染线程使用；创建后跨线程移动一次。
unsafe impl Send for Layer {}
impl Layer {
    fn new(w: i32, h: i32) -> Layer {
        unsafe {
            let hdc = CreateCompatibleDC(0);
            let mut bmi: BITMAPINFO = zeroed();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w; bmi.bmiHeader.biHeight = -h; bmi.bmiHeader.biPlanes = 1; bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB as u32;
            let mut bits: *mut c_void = null_mut();
            let bmp = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, 0, 0);
            SelectObject(hdc, bmp);
            Layer { hdc, bmp, bits: bits as *mut u8, w, h }
        }
    }
    fn present(&self, hwnd: HWND, x: i32, y: i32) {
        unsafe {
            let screen = GetDC(0);
            let mut blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let mut size = SIZE { cx: self.w, cy: self.h };
            let mut dst = POINT { x, y }; let mut src = POINT { x: 0, y: 0 };
            UpdateLayeredWindow(hwnd, screen, &mut dst, &mut size, self.hdc, &mut src, 0, &mut blend, ULW_ALPHA);
            ReleaseDC(0, screen);
        }
    }
}

fn blit(layer: &Layer, frame: &[u8], mirror: bool) {
    let (w, h) = (layer.w as usize, layer.h as usize);
    let scale = SPR as f32 / w as f32;
    unsafe {
        let out = std::slice::from_raw_parts_mut(layer.bits, w * h * 4);
        let px = |x: usize, y: usize, c: usize| -> f32 { frame[(y * SPR + x) * 4 + c] as f32 };
        for y in 0..h {
            let sy = ((y as f32 + 0.5) * scale - 0.5).clamp(0.0, (SPR - 1) as f32);
            let y0 = sy.floor() as usize; let y1 = (y0 + 1).min(SPR - 1); let fy = sy - y0 as f32;
            for x in 0..w {
                let sx = ((x as f32 + 0.5) * scale - 0.5).clamp(0.0, (SPR - 1) as f32);
                let x0 = sx.floor() as usize; let x1 = (x0 + 1).min(SPR - 1); let fx = sx - x0 as f32;
                let mut rgba = [0f32; 4];
                for (xx, yy, wgt) in [(x0, y0, (1.0 - fx) * (1.0 - fy)), (x1, y0, fx * (1.0 - fy)), (x0, y1, (1.0 - fx) * fy), (x1, y1, fx * fy)] {
                    for c in 0..4 { rgba[c] += px(xx, yy, c) * wgt; }
                }
                let a = rgba[3] / 255.0;
                let xi = if mirror { w - 1 - x } else { x };
                let o = (y * w + xi) * 4;
                out[o] = (rgba[2] * a) as u8; out[o + 1] = (rgba[1] * a) as u8; out[o + 2] = (rgba[0] * a) as u8; out[o + 3] = rgba[3] as u8;
            }
        }
    }
}

fn make_window(hinst: HINSTANCE, class: &str, w: i32, h: i32) -> HWND {
    unsafe {
        let name: Vec<u16> = class.encode_utf16().chain(std::iter::once(0)).collect();
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32, style: 0, lpfnWndProc: Some(wndproc), cbClsExtra: 0, cbWndExtra: 0, hInstance: hinst,
            hIcon: 0, hCursor: 0, hbrBackground: 0, lpszMenuName: null(), lpszClassName: name.as_ptr(), hIconSm: 0,
        };
        RegisterClassExW(&wc);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            name.as_ptr(), name.as_ptr(), WS_POPUP, 0, 0, w, h, 0, 0, hinst, null(),
        )
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, _lp: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => {
            match wp {
                1 => { let v = !VISIBLE.load(Ordering::Relaxed); VISIBLE.store(v, Ordering::Relaxed); if !v { ShowWindow(BIRD, SW_HIDE); ShowWindow(DOT, SW_HIDE); } }
                _ => QUIT.store(true, Ordering::Relaxed),
            }
            0
        }
        WM_DESTROY => { PostQuitMessage(0); 0 }
        _ => DefWindowProcW(hwnd, msg, wp, _lp),
    }
}

unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        match wp as u32 {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => PECK.store(now_ms() + 400, Ordering::Relaxed),
            WM_MOUSEWHEEL => FLICK.store(now_ms() + 400, Ordering::Relaxed),
            _ => {}
        }
    }
    CallNextHookEx(0 as HHOOK, code, wp, lp)
}

fn blank_cursor() -> HCURSOR {
    unsafe {
        let mask = CreateBitmap(1, 1, 1, 1, [0xFFu8; 4].as_ptr() as *const c_void);
        let color = CreateBitmap(1, 1, 1, 32, [0u8; 4].as_ptr() as *const c_void);
        let info = ICONINFO { fIcon: 0, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        CreateIconIndirect(&info)
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let hide_cursor = args.iter().any(|a| a == "--hide-cursor");
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("燕随 SwallowFollow 0.1\n  (无参数)        跟随鼠标的燕子（系统指针保留）\n  --hide-cursor   隐藏系统指针，用湖光点标出真实位置\n  快捷键：Ctrl+Alt+Shift+S 显隐，Ctrl+Alt+Shift+Q 退出");
        return;
    }
    let frames = parse();
    unsafe {
        let hinst = GetModuleHandleW(null());
        let scale = (GetDpiForSystem() as f32 / 96.0).max(1.0);
        let size = (SPR as f32 * scale).round() as i32;
        let bird = make_window(hinst, "SwallowFollow", size, size);
        let dot_size = (12.0 * scale).round() as i32;
        let dot = make_window(hinst, "SwallowFollowDot", dot_size, dot_size);
        BIRD = bird; DOT = dot;
        RegisterHotKey(bird, 1, (MOD_CONTROL | MOD_ALT | MOD_SHIFT) as u32, 'S' as u32);
        RegisterHotKey(bird, 2, (MOD_CONTROL | MOD_ALT | MOD_SHIFT) as u32, 'Q' as u32);
        let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hinst, 0);
        let hidden_ids: [PCWSTR; 14] = [IDC_ARROW, IDC_IBEAM, IDC_WAIT, IDC_CROSS, IDC_UPARROW, IDC_SIZENWSE, IDC_SIZENESW, IDC_SIZEWE, IDC_SIZENS, IDC_SIZEALL, IDC_NO, IDC_HAND, IDC_APPSTARTING, IDC_HELP];
        if hide_cursor { let blank = blank_cursor(); for id in hidden_ids { SetSystemCursor(blank, id as usize as u32); } }
        let bird_layer = Layer::new(size, size);
        let dot_layer = Layer::new(dot_size, dot_size);
        ShowWindow(bird, SW_SHOWNOACTIVATE);
        if hide_cursor { ShowWindow(dot, SW_SHOWNOACTIVATE); }
        thread::spawn(move || {
            let fr = &frames;
            let mut pos = (0f32, 0f32); let mut have = false;
            let mut facing_right = false; let mut state = 0u8; let mut frame = 0usize; let mut last_frame_at = Instant::now();
            let mut last_presented: Option<(usize, bool)> = None;
            let dot_out = std::slice::from_raw_parts_mut(dot_layer.bits, (dot_layer.w * dot_layer.h * 4) as usize);
            loop {
                if QUIT.load(Ordering::Relaxed) { break }
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                let (px, py) = (pt.x as f32, pt.y as f32);
                let t = now_ms();
                let pecking = PECK.load(Ordering::Relaxed) > t; let flicking = FLICK.load(Ordering::Relaxed) > t && !pecking;
                if !have { pos = (px, py); have = true; }
                let dist = ((px - pos.0).powi(2) + (py - pos.1).powi(2)).sqrt();
                let flying = dist > 48.0;
                let dx = px - pos.0;
                if dx.abs() > 10.0 { facing_right = dx > 0.0; }
                let new_state: u8 = if pecking { 2 } else if flicking { 3 } else if flying { 1 } else { 0 };
                if new_state != state { state = new_state; frame = 0; last_frame_at = Instant::now(); }
                let count = fr.state.iter().filter(|s| **s == state).count();
                let mut interval = 1000.0 / STATE_FPS[state as usize];
                if state == 1 { interval /= 1.0 + (dist / 400.0).min(1.5); }
                if last_frame_at.elapsed().as_secs_f32() * 1000.0 >= interval {
                    frame += 1; last_frame_at = Instant::now();
                    if frame >= count { frame = if state >= 2 { count - 1 } else { 0 }; }
                }
                let (offx, offy) = if state == 2 { (if facing_right { -14.0 } else { 14.0 }, 14.0) } else if flying { (if facing_right { -40.0 } else { 40.0 }, 30.0) } else { (if facing_right { -30.0 } else { 30.0 }, 32.0) };
                let beakx = if facing_right { SPR as f32 - BEAK.0 } else { BEAK.0 };
                let desired = (px + (offx - beakx) * scale, py + (offy - BEAK.1) * scale);
                let k = if flying { 0.22 } else { 0.10 };
                pos.0 += (desired.0 - pos.0) * k; pos.1 += (desired.1 - pos.1) * k;
                if VISIBLE.load(Ordering::Relaxed) {
                    let (x, y) = (pos.0.round() as i32, pos.1.round() as i32);
                    if last_presented != Some((frame, facing_right)) {
                        let idx = fr.state.iter().enumerate().filter(|(_, s)| **s == state).nth(frame).map(|(i, _)| i).unwrap_or(0);
                        blit(&bird_layer, fr.data[idx], facing_right);
                        bird_layer.present(bird, x, y);
                        last_presented = Some((frame, facing_right));
                    } else {
                        SetWindowPos(bird, 0, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                    }
                    if hide_cursor {
                        let r = dot_layer.w as f32 / 2.0;
                        for yy in 0..dot_layer.h { for xx in 0..dot_layer.w {
                            let d = ((xx as f32 + 0.5 - r).powi(2) + (yy as f32 + 0.5 - r).powi(2)).sqrt();
                            let (b, g, rr, a): (u8, u8, u8, u8) = if d < r * 0.42 { (236, 246, 250, 255) } else if d < r * 0.62 { (196, 226, 236, 230) } else if d < r * 0.9 { (40, 68, 92, 160) } else { (0, 0, 0, 0) };
                            let o = ((yy * dot_layer.w + xx) * 4) as usize; let af = a as f32 / 255.0;
                            dot_out[o] = (b as f32 * af) as u8; dot_out[o + 1] = (g as f32 * af) as u8; dot_out[o + 2] = (rr as f32 * af) as u8; dot_out[o + 3] = a;
                        } }
                        dot_layer.present(dot, pt.x - dot_layer.w / 2, pt.y - dot_layer.h / 2);
                    }
                }
                Sleep(8);
            }
        });
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            if QUIT.load(Ordering::Relaxed) { break }
            TranslateMessage(&msg); DispatchMessageW(&msg);
        }
        UnregisterHotKey(bird, 1); UnregisterHotKey(bird, 2);
        if hook != 0 as HHOOK { UnhookWindowsHookEx(hook); }
        if hide_cursor { SystemParametersInfoW(SPI_SETCURSORS, 0, null_mut(), SPIF_SENDCHANGE); }
        DestroyWindow(bird); DestroyWindow(dot);
    }
}
