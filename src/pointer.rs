//! 小猫负责动画，系统光标只画精确热点。运动取真实位移，不取窗口左上角与鼠标的距离。
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::ptr::null_mut;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::Win32::Graphics::Gdi::*;

use std::f32::consts::{PI, TAU};

// pos 是屏幕上的身体中心，不是紧跟热点的窗口左上角。只允许追赶改变它。
#[derive(Default)]
pub struct Follow {
    last: Option<i64>,
    pos: (f32, f32),
    yaw: f32,
    aim: f32,
    gaze: (f32, f32),
    pub walking: bool,
    velocity: (f32, f32),
    last_cursor: (f32, f32),
    cursor_speed: f32,
    bound_start: Option<i64>,
    bound_ready: bool,
    calm_ms: f32,
    orbit: f32,
    lap: f32,
    last_arc: i64,
    pleased: Option<i64>,
    pub looking: bool,
}

fn angle_delta(from: f32, to: f32) -> f32 {
    (to - from + PI).rem_euclid(TAU) - PI
}

impl Follow {
    pub fn yaw(&self) -> f32 { self.yaw }

    pub fn bound_phase(&self, now: i64) -> Option<f32> {
        let elapsed = now.saturating_sub(self.bound_start?);
        (0..410).contains(&elapsed).then_some(elapsed as f32 / 410.)
    }

    pub fn circling(&self) -> bool { self.orbit.abs() > 1.15 }

    pub fn delight(&self, now: i64) -> Option<f32> {
        let age = now.saturating_sub(self.pleased?);
        (0..650).contains(&age).then_some(age as f32/650.)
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
            self.pos = (fit(x+0.43*w, left, right), fit(y+0.08*w, top, bottom));
            self.gaze = (x, y);
            self.last_cursor = (x, y);
            self.bound_ready = true;
        }
        let movement = (x-self.last_cursor.0).hypot(y-self.last_cursor.1);
        self.last_cursor = (x,y);
        let filter = 1. - (-dt / 55.).exp();
        self.cursor_speed += (movement/dt - self.cursor_speed)*filter;
        let (dx, dy) = (x - self.pos.0, y - self.pos.1);
        let dist = dx.hypot(dy);
        let stop = 0.43*w;
        // 先求允许停留的最近位置，再沿路追它；切屏不把猫钳到另一块屏的边界。
        let gap = stop.min(dist) / dist.max(0.001);
        let gx = fit(x - dx*gap, left, right) - self.pos.0;
        let gy = fit(y - dy*gap, top, bottom) - self.pos.1;
        let remaining = gx.hypot(gy);
        self.walking = remaining > 0.45 && (self.walking || dist > 0.68*w
            || self.pos.0 < left as f32 || self.pos.0 >= right as f32
            || self.pos.1 < top as f32 || self.pos.1 >= bottom as f32);
        let (ux,uy) = (gx/remaining.max(0.001), gy/remaining.max(0.001));
        if !self.walking && self.cursor_speed < 0.24 {
            self.calm_ms += dt;
            if self.calm_ms > 240. { self.bound_ready = true; }
        } else { self.calm_ms = 0.; }
        let pace = [0.72, 1., 1.27][speed as usize];
        let unit = (w/96.).clamp(0.85,1.5);
        if self.bound_ready && self.bound_phase(now).is_none()
            && remaining > (w*2.6).max(210.) && self.cursor_speed > 1.35*unit {
            self.bound_start = Some(now);
            self.bound_ready = false;
        }
        // 长距离只改变目标速度，不反推位置。蓄力、腾空、落地依次加减速。
        if self.walking {
            let phase = self.bound_phase(now);
            let flight = phase.map_or(0., |p| (((p-0.09)/0.78).clamp(0.,1.)*PI).sin().max(0.));
            // 远处提速，最后一段连续收速；落地时不重复蓄力。
            let far = ((remaining-70.*unit)/(350.*unit)).clamp(0.,1.);
            let vmax = (1.88 + 1.12*far + 0.58*flight)*pace*unit;
            let lead = 0.10*unit + remaining/146. + 0.48*self.cursor_speed;
            let braking = (remaining*0.042*pace*unit).sqrt().min(remaining/42.);
            let launch = if phase.is_some_and(|p| p < 0.09) { 0.18 } else { 1. };
            let target = vmax.min(lead).min(braking) * launch;
            let (vx,vy) = self.velocity;
            let (ax,ay) = (ux*target-vx, uy*target-vy);
            let accel = if phase.is_some() { 0.035 } else { 0.014 + 0.007*far };
            let amount = (accel * dt * pace * unit / ax.hypot(ay).max(0.001)).min(1.);
            let (mut vx,mut vy) = (vx+ax*amount, vy+ay*amount);
            // 不追过目标：剩余量小于一个时间步时就地收脚，不产生弹簧回摆。
            if vx*ux + vy*uy < 0. { vx=0.; vy=0.; }
            let step = dt.min(remaining / vx.hypot(vy).max(0.001));
            self.pos.0 += vx*step;
            self.pos.1 += vy*step;
            self.velocity = (vx,vy);
        } else { self.velocity = (0.,0.); }

        // 面向猫与热点的连线，穿过中心时保留原方向；用最短弧转向而非突然镜像。
        if self.walking || dist < 0.18*w { self.lap = 0.; self.pleased = None; }
        let (vx, vy) = (self.pos.0 - x, self.pos.1 - y);
        if vx.hypot(vy) > 0.09 * w {
            let target = vy.atan2(vx);
            let d = angle_delta(self.aim, target);
            if d.abs() > 0.025 {
                // 平滑绕行累计转角；来回甩动的半周折返不应被当作绕行。
                if d.abs() < 1.35 && dist < 1.5*w {
                    self.orbit += d;
                    if !self.walking && dist >= 0.18*w {
                        if now.saturating_sub(self.last_arc)>250 { self.lap = 0.; }
                        self.last_arc = now;
                        self.lap += d;
                        if self.lap.abs() >= TAU-0.08 {
                            if self.pleased.is_none_or(|t| now.saturating_sub(t)>1300) {
                                self.pleased = Some(now);
                            }
                            self.lap = 0.;
                        }
                    }
                } else { self.orbit = 0.; self.lap = 0.; }
                self.aim = target;
            }
        }
        self.looking = (x - self.gaze.0).hypot(y - self.gaze.1) >= (0.055 * w).max(3.);
        if self.looking { self.gaze = (x, y); }
        if previous.is_none() { self.yaw = self.aim; }
        self.orbit *= (-dt / 410.).exp();
        let delta = angle_delta(self.yaw, self.aim);
        let max_turn = dt * 0.014;
        let turn = if delta.abs() < 0.015 { delta } else { delta * (1.0 - (-dt / 42.0).exp()) };
        self.yaw = (self.yaw + turn.clamp(-max_turn, max_turn)).rem_euclid(TAU);
        ((self.pos.0 - r).round() as i32, (self.pos.1 - r).round() as i32)
    }
}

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

    #[test]
    fn tracking_stops_without_drift_and_respects_negative_monitor_origins() {
        let mut cat = Follow::default();
        let screen = (-1920, -200, 0, 880);
        let target = (-1340, 56);
        cat.update((-1850, 210), screen, 96, 1, 0);
        for i in 1..=120 { cat.update(target, screen, 96, 1, i * 16); }
        let last = cat.update(target, screen, 96, 1, 2000);
        assert_eq!(last, cat.update(target, screen, 96, 1, 2016));
        assert!(cat.yaw().cos() < 0.);
        for i in 1..=140 { cat.update((-1,879),screen,96,1,2016+i*16); }
        let (x,y)=cat.update((-1,879),screen,96,1,4272);
        assert!(x + 96 <= 0 && y + 96 <= 880);
        for i in 1..=150 { cat.update((1,2),(0,0,1920,1080),96,1,4272+i*16); }
        let (x,y)=cat.update((1,2),(0,0,1920,1080),96,1,6700);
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
            facing.push((f.yaw() * 1000.) as i32);
        }
        facing.sort_unstable();
        facing.dedup();
        assert!(facing.len() > 64, "only {} directions", facing.len());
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

    #[test]
    fn large_pointer_flick_travels_the_full_distance_without_snapping_or_rebounding() {
        for delay in [8, 16, 32] {
            let mut f = Follow::default();
            let screen = (0,0,3840,2160);
            f.update((2200, 400), screen, 96, 1, 0);
            let mut last = f.center().0;
            for i in 1..=400 {
                f.update((200, 400), screen, 96, 1, i * delay);
                let x = f.center().0;
                assert!(last-x <= 3.6*delay as f32 + 0.1, "teleport: {} in {}ms", last-x, delay);
                assert!(x <= last + 0.001 && x >= 200., "overshot target");
                last=x;
            }
            assert!(!f.walking && last < 244.);
        }
    }

    #[test]
    fn an_orbit_is_not_a_shake_and_flicks_do_not_restart_the_jump() {
        let mut f=Follow::default();
        let screen=(0,0,3840,2160);
        f.update((500,400),screen,96,1,0);
        let (cx,cy)=f.center();
        for i in 1..=80 {
            let a=TAU*i as f32/40.;
            let pt=((cx-40.*a.cos()) as i32,(cy-40.*a.sin()) as i32);
            f.update(pt, screen, 96, 1, i*16);
            assert_eq!(f.center(), (cx,cy));
            assert!(f.bound_phase(i*16).is_none());
            if i>15 { assert!(f.circling()); }
            if i<38 { assert!(f.delight(i*16).is_none()); }
        }

        assert!(f.delight(80*16).is_some());
        let mut flights=0;
        for i in 81..=180 {
            f.update((1800+i as i32*8,400),screen,96,1,i*16);
            if f.bound_phase(i*16)==Some(0.) { flights+=1; }
        }
        assert_eq!(flights,1);
        assert_eq!(f.delight(180*16),None);
    }

    #[test]
    fn default_pace_closes_two_thousand_pixels_in_under_1300ms() {
        for size in [64,96,128] {
            let mut f=Follow::default();
            let bounds=(0,0,3840,2160);
            f.update((2200,400),bounds,size,1,0);
            for i in 1..=81 { f.update((200,400),bounds,size,1,i*16); }
            assert!(!f.walking, "size={size}, remaining={}",f.center().0-200.);
        }
    }
}
