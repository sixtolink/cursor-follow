//! Windows 独有的指针替代：系统光标只画精确热点（圆点），--cursor-guard 子进程在主程序意外退出时重载用户原方案。
//! 跟随算法 Follow 已拆到 follow.rs；本模块只在 Windows 编译（main.rs 里 #[cfg(windows)] mod pointer）。

use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::ptr::null_mut;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::Win32::Graphics::Gdi::*;


// 以热点像素的中心为圆心，深色实心 + 白边。按覆盖率写预乘 BGRA。
fn marker(w: i32, h: i32) -> Vec<u8> {
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    let r = (w.min(h) as f32 * 0.145).clamp(4.0, 13.0);
    for y in 0..h {
        for x in 0..w {
            let d = ((x - w/2) as f32).hypot((y - h/2) as f32);
            let alpha = (r + 0.5 - d).clamp(0., 1.);
            let edge = (d - r * 0.64 + 0.5).clamp(0., 1.);
            let p = ((y*w + x)*4) as usize;
            for (i, v) in [48., 36., 33.].iter().enumerate() {
                pixels[p+i] = ((v + (255.-v)*edge)*alpha).round() as u8;
            }
            pixels[p+3] = (alpha*255.).round() as u8;
        }
    }
    pixels
}

unsafe fn make_cursor(pixels: &[u8], w: i32, h: i32) -> HCURSOR {
    if w <= 0 || h <= 0 || pixels.len() != (w*h*4) as usize { return 0; }
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = w;
    bmi.bmiHeader.biHeight = -h;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    let dc = CreateCompatibleDC(0);
    if dc == 0 { return 0; }
    let mut bits = null_mut();
    let color = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, 0, 0);
    DeleteDC(dc);
    if color == 0 { return 0; }
    if bits.is_null() { DeleteObject(color); return 0; }
    std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast(), pixels.len());
    let mask = CreateBitmap(w, h, 1, 1, std::ptr::null());
    if mask == 0 { DeleteObject(color); return 0; }
    let info = ICONINFO { fIcon: 0, xHotspot: (w/2) as u32, yHotspot: (h/2) as u32,
                          hbmMask: mask, hbmColor: color };
    let cursor = CreateIconIndirect(&info);
    DeleteObject(mask);
    DeleteObject(color);
    cursor
}


fn reload_scheme() -> bool {
    unsafe { SystemParametersInfoW(SPI_SETCURSORS, 0, null_mut(), 0) != 0 }
}

/// 仅在管道先收到启用信号，又在没有解除信号的情况下断开才恢复。
/// 即使主程序崩溃或被强制结束，当前用户的方案也不会停留在热点模式。
pub fn guard() {
    let mut input = std::io::stdin().lock();
    let mut buf = [0];
    if input.read_exact(&mut buf).is_ok() && buf == [1] {
        if input.read_exact(&mut buf).is_err() || buf != [0] { reload_scheme(); }
    }
}

#[derive(Default)]
pub struct Pointer(Option<Child>);

impl Pointer {
    pub fn active(&self) -> bool { self.0.is_some() }

    pub fn set(&mut self, enable: bool) -> bool {
        if enable == self.active() { return true; }
        if !enable {
            let mut guard = self.0.take().unwrap();
            let restored = reload_scheme();
            if let Some(mut tx) = guard.stdin.take() {
                if restored { let _ = tx.write_all(&[0]); }
            }
            let _ = guard.wait();
            return restored;
        }
        let Ok(exe) = std::env::current_exe() else { return false };
        let Ok(mut guard) = Command::new(exe).arg("--cursor-guard")
            .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
            else { return false };
        if guard.stdin.as_mut().unwrap().write_all(&[1]).is_err() {
            let _ = guard.wait();
            return false;
        }
        self.0 = Some(guard);
        unsafe {
            let (w, h) = (GetSystemMetrics(SM_CXCURSOR), GetSystemMetrics(SM_CYCURSOR));
            let pixels = marker(w, h);
            // 保留文本、窗口缩放和忙碌等专业指针，不写 Cursors 注册表。
            for id in [OCR_NORMAL, OCR_HAND, OCR_HELP] {
                let cur = make_cursor(&pixels, w, h);
                if cur == 0 || SetSystemCursor(cur, id) == 0 {
                    self.set(false);
                    return false;
                }
            }
        }
        true
    }
}

impl Drop for Pointer {
    fn drop(&mut self) { self.set(false); }
}

pub fn busy() -> bool {
    unsafe {
        let mut info: CURSORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
        GetCursorInfo(&mut info) != 0 && info.flags & CURSOR_SHOWING != 0 && info.hCursor != 0
            && (info.hCursor == LoadCursorW(0, IDC_WAIT) || info.hCursor == LoadCursorW(0, IDC_APPSTARTING))
    }
}

pub fn bounds(point: windows_sys::Win32::Foundation::POINT) -> (i32, i32, i32, i32) {
    use windows_sys::Win32::Graphics::Gdi::*;
    unsafe {
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return (0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        }
        let r = info.rcMonitor;
        (r.left, r.top, r.right, r.bottom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn circular_cursor_has_smooth_edges_and_center_hotspot() {
        for size in [32, 48, 64] {
            let pixels = marker(size, size);
            let mid = size / 2;
            let alpha = |x: i32, y: i32| pixels[((y*size + x)*4 + 3) as usize];
            assert_eq!(alpha(mid, mid), 255);
            assert_eq!(alpha(0, 0), 0);
            assert!(pixels.chunks_exact(4).any(|p| (1..255).contains(&p[3])));
            assert!(pixels.chunks_exact(4).all(|p| p[..3].iter().all(|&c| c <= p[3])));
            assert!(pixels.chunks_exact(4).any(|p| p[0] > 220));
            for y in 1..size { for x in 1..size {
                assert_eq!(alpha(x, y), alpha(y, size-x));
            } }
            unsafe {
                let cur = make_cursor(&pixels, size, size);
                let mut info: ICONINFO = std::mem::zeroed();
                assert_ne!(cur, 0);
                assert_ne!(GetIconInfo(cur, &mut info), 0);
                assert_eq!(info.fIcon, 0);
                assert_eq!((info.xHotspot, info.yHotspot), (mid as u32, mid as u32));
                assert_ne!(info.hbmColor, 0);
                DeleteObject(info.hbmColor);
                DeleteObject(info.hbmMask);
                DestroyCursor(cur);
            }
        }
    }
}
