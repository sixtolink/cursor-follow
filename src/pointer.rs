//! 小猫负责动画，系统光标只画精确热点。运动取真实位移，不取窗口左上角与鼠标的距离。
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::ptr::null_mut;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use std::f32::consts::{PI, TAU};

// pos 是屏幕上的身体中心，不是紧跟热点的窗口左上角。只允许追赶改变它。
#[derive(Default)]
pub struct Follow {
    last: Option<i64>,
    pos: (f32, f32),
    yaw: f32,
    aim: f32,
    gaze: (f32, f32),
    pub direction: (f32, f32),
    pub walking: bool,
    pub looking: bool,
}

fn angle_delta(from: f32, to: f32) -> f32 {
    (to - from + PI).rem_euclid(TAU) - PI
}

impl Follow {
    pub fn turning(&self) -> bool { angle_delta(self.yaw, self.aim).abs() > 0.16 }

    pub fn turn_index(&self) -> usize {
        ((self.yaw * 32.0 / TAU).round() as i32).rem_euclid(32) as usize
    }

    pub fn center(&self) -> (f32, f32) { self.pos }

    pub fn update(&mut self, point: (i32, i32), screen: (i32, i32, i32, i32),
                  size: i32, speed: i32, now: i64) -> (i32, i32) {
        let (x, y) = (point.0 as f32, point.1 as f32);
        let (left, top, right, bottom) = screen;
        let w = size as f32;
        let r = w * 0.5;
        let fit = |p: f32, lo: i32, hi: i32| p.clamp(lo as f32 + r, (hi - size).max(lo) as f32 + r);
        let previous = self.last.replace(now);
        let dt = (now - previous.unwrap_or(now)).clamp(1, 48) as f32;
        if previous.is_none() {
            self.pos = (x + 0.43 * w, y + 0.08 * w);
            self.gaze = (x, y);
        }
        // 追赶用内外双阈值，停下后留出重新瞄准的小范围，防止边缘反复启停。
        let (dx, dy) = (x - self.pos.0, y - self.pos.1);
        let dist = dx.hypot(dy);
        let stop = 0.43 * w;
        self.walking = dist > if self.walking { stop + 0.8 } else { 0.68 * w };
        if self.walking {
            let rate = [100., 56., 28.][speed as usize];
            let remaining = (dist - stop) * (-dt / rate).exp();
            let gap = (stop + remaining).min(1.8 * w);
            self.pos = (x - dx * gap / dist, y - dy * gap / dist);
        }
        self.pos = (fit(self.pos.0, left, right), fit(self.pos.1, top, bottom));

        // 面向猫与热点的连线，穿过中心时保留原方向；用最短弧转向而非突然镜像。
        let (vx, vy) = (self.pos.0 - x, self.pos.1 - y);
        if vx.hypot(vy) > 0.09 * w {
            let target = vy.atan2(vx);
            if angle_delta(self.aim, target).abs() > 0.09 { self.aim = target; }
        }
        self.looking = (x - self.gaze.0).hypot(y - self.gaze.1) >= (0.055 * w).max(3.);
        if self.looking { self.gaze = (x, y); }
        if previous.is_none() { self.yaw = self.aim; }
        let delta = angle_delta(self.yaw, self.aim);
        let max_turn = dt * 0.014;
        let turn = if delta.abs() < 0.015 { delta } else { delta * (1.0 - (-dt / 42.0).exp()) };
        self.yaw = (self.yaw + turn.clamp(-max_turn, max_turn)).rem_euclid(TAU);
        self.direction = (-self.yaw.cos(), -self.yaw.sin());
        ((self.pos.0 - r).round() as i32, (self.pos.1 - r).round() as i32)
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
        cat.update((-1850, 210), screen, 96, 1, 0);
        for i in 1..=120 { cat.update(target, screen, 96, 1, i * 16); }
        let last = cat.update(target, screen, 96, 1, 2000);
        assert_eq!(last, cat.update(target, screen, 96, 1, 2016));
        assert!(cat.direction.0 > 0.0);
        let (x, y) = cat.update((-1, 879), screen, 96, 1, 2032);
        assert!(x + 96 <= 0 && y + 96 <= 880);
        let (x, y) = cat.update((1, 2), (0, 0, 1920, 1080), 96, 1, 2048);
        assert!(x >= 0 && y >= 0);
    }

    #[test]
    fn nearby_cursor_turns_the_cat_without_moving_its_feet() {
        let mut f = Follow::default();
        let bounds = (-1920, 0, 0, 1080);
        let origin = f.update((-900, 260), bounds, 64, 1, 0);
        let center = (origin.0 + 32, origin.1 + 32);
        let mut facing = Vec::new();
        for i in 1..=96 {
            let a = std::f32::consts::TAU * i as f32 / 96.;
            let pt = (center.0 - (26. * a.cos()) as i32, center.1 - (26. * a.sin()) as i32);
            assert_eq!(origin, f.update(pt, bounds, 64, 1, i * 16));
            assert!(!f.walking);
            facing.push(f.turn_index());
        }
        facing.sort_unstable();
        facing.dedup();
        assert!(facing.len() >= 26, "only {} directions", facing.len());
    }

    #[test]
    fn micro_jitter_and_deliberate_travel_have_separate_thresholds() {
        let mut f = Follow::default();
        let bounds = (0, 0, 1920, 1080);
        let start = f.update((500, 400), bounds, 64, 1, 0);
        for i in 1..100 {
            let offset = ((i * 13) % 21) as i32 - 10;
            assert_eq!(start, f.update((500 + offset, 400 - offset / 2), bounds, 64, 1, i * 16));
            assert!(!f.walking);
        }
        let mut stop = start;
        for i in 100..220 { stop = f.update((300, 400), bounds, 64, 1, i * 16); }
        assert!(stop.0 < start.0 - 160);
        assert!(!f.walking);
        for i in 220..260 {
            assert_eq!(stop, f.update((304, 405), bounds, 64, 1, i * 16));
        }
    }

    #[test]
    fn near_motion_only_turns() {
        let mut f=Follow::default();
        let p=f.update((500, 400),(0,0,1920,1080),64,1,0);
        for _ in 0..12 { assert_eq!(p,f.update((505,404),(0,0,1920,1080),64,1,16)); }
    }
}
