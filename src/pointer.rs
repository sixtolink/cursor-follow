//! 小猫负责动画，系统光标只画精确热点。运动取真实位移，不取窗口左上角与鼠标的距离。
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::ptr::null_mut;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Default)]
pub struct Follow {
    last: Option<(i32, i32)>,
    pos: (f32, f32),
    pub direction: (f32, f32),
}

impl Follow {
    pub fn update(&mut self, point: (i32, i32), screen: (i32, i32, i32, i32),
                  size: i32, speed: i32) -> (i32, i32) {
        let (px, py) = point;
        let first = self.last.is_none();
        if let Some((x, y)) = self.last {
            let (dx, dy) = ((px - x) as f32, (py - y) as f32);
            let dist = dx.hypot(dy);
            if dist >= 2.0 {
                let a = (dist / 24.0).clamp(0.38, 1.0);
                let vx = self.direction.0 * (1.0 - a) + dx / dist * a;
                let vy = self.direction.1 * (1.0 - a) + dy / dist * a;
                let len = vx.hypot(vy);
                self.direction = if len < 0.15 { (dx / dist, dy / dist) } else { (vx / len, vy / len) };
                self.last = Some(point);
            }
        } else {
            self.last = Some(point);
            self.direction = (-1.0, 0.0);
        }
        let (left, top, right, bottom) = screen;
        let w = size as f32;
        let (dx, dy) = self.direction;
        let x = px as f32 - w * (0.5 + 0.42 * dx);
        let y = py as f32 - w * (0.5 + 0.42 * dy - 0.12 * dx.abs());
        let k = if first { 1.0 } else { [0.15, 0.28, 0.50][speed as usize] };
        let approach = |a: f32, b: f32, lo: i32, hi: i32| {
            let next = a + (b - a) * k;
            // 远距离移屏后不让小猫留在上一块屏幕。
            next.clamp(b - w * 1.5, b + w * 1.5).clamp(lo as f32, (hi - size).max(lo) as f32)
        };
        self.pos.0 = approach(self.pos.0, x, left, right);
        self.pos.1 = approach(self.pos.1, y, top, bottom);
        (self.pos.0.round() as i32, self.pos.1.round() as i32)
    }
}

/// 左向为原画；正背面不翻转，斜向与侧面按运动水平分量翻转。
pub fn directional(state: u8, (dx, dy): (f32, f32)) -> (u8, bool) {
    if !matches!(state, 1 | 9) || dy.abs() <= dx.abs() * 0.4142 {
        return (state, dx > 0.0);
    }
    let vertical = dx.abs() < dy.abs() * 0.4142;
    let base = if state == 1 { 24 } else { 20 };
    (base + if vertical { 0 } else { 2 } + u8::from(dy > 0.0), !vertical && dx > 0.0)
}

// 单色双层小点：内部黑、外圈白，既不会被猫的缓动拖慢，也能在深浅背景上看清。
fn marker(w: i32, h: i32) -> (Vec<u8>, Vec<u8>, i32) {
    let stride = ((w + 15) / 16 * 2) as usize;
    let mut and = vec![255; stride * h as usize];
    let mut xor = vec![0; and.len()];
    let hot = w.min(h) / 2;
    let radius = (hot / 5).max(3);
    for y in 0..h {
        for x in 0..w {
            let d = (x - hot).pow(2) + (y - hot).pow(2);
            if d <= radius * radius {
                let i = y as usize * stride + (x / 8) as usize;
                let bit = 128 >> (x % 8);
                and[i] &= !bit;
                if d > (radius - 2).pow(2) { xor[i] |= bit; }
            }
        }
    }
    (and, xor, hot)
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
            let (and, xor, hot) = marker(w, h);
            // 保留文本、窗口缩放和忙碌等专业指针，不写 Cursors 注册表。
            for id in [OCR_NORMAL, OCR_HAND, OCR_HELP] {
                let cur = CreateCursor(0, hot, hot, w, h, and.as_ptr().cast(), xor.as_ptr().cast());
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
    fn precise_marker_is_visible_on_light_and_dark_desktops() {
        for size in [32, 48, 64] {
            let (and, xor, hot) = marker(size, size);
            let bit = |plane: &[u8], x: i32, y: i32| {
                plane[((y * size + x) / 8) as usize] & (128 >> (x % 8)) != 0
            };
            assert!(bit(&and, 0, 0));
            assert!(!bit(&and, hot, hot));
            assert!(!bit(&xor, hot, hot));
            assert!(xor.iter().any(|&byte| byte != 0));
            assert!(and.iter().zip(xor).all(|(a, b)| a & b == 0));
        }
    }

    #[test]
    fn all_directions_and_gaits_have_matching_frames() {
        for (angle, walk, mirror) in [(0, 9, true), (45, 23, true), (90, 21, false),
            (135, 23, false), (180, 9, false), (225, 22, false), (270, 20, false), (315, 22, true)] {
            let (dy, dx) = (angle as f32).to_radians().sin_cos();
            assert_eq!(directional(9, (dx, dy)), (walk, mirror));
            assert_eq!(directional(1, (dx, dy)), (if walk == 9 { 1 } else { walk + 4 }, mirror));
        }
        assert_eq!(directional(2, (-1., 1.)), (2, false));
    }

    #[test]
    fn tracking_stops_without_drift_and_respects_negative_monitor_origins() {
        let mut cat = Follow::default();
        let screen = (-1920, -200, 0, 880);
        let target = (-1340, 56);
        cat.update((-1850, 210), screen, 96, 1);
        for _ in 0..120 { cat.update(target, screen, 96, 1); }
        let last = cat.update(target, screen, 96, 1);
        assert_eq!(last, cat.update(target, screen, 96, 1));
        assert!(cat.direction.0 > 0.0);
        let (x, y) = cat.update((-1, 879), screen, 96, 1);
        assert!(x + 96 <= 0 && y + 96 <= 880);
        let (x, y) = cat.update((1, 2), (0, 0, 1920, 1080), 96, 1);
        assert!(x >= 0 && y >= 0);
    }
}
