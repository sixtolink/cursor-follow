//! Linux(X11) 平台层（x11rb 0.13 + ksni 0.4 + global-hotkey 0.11 + cpal 0.18），按 docs/架构/平台抽象层.md §5 实现。
//! 自己的轮询循环（§3.3）：15 ms 节拍 → Tick；每轮排空 platform::post() 的邮箱（热键库、托盘服务、更新检查都在别的线程）；
//! 滚轮走 XInput2 raw button 事件；指针与按键每拍 QueryPointer；音量键 QueryKeymap。X11 无权限体系，全部免权限。
//! 不做 / 降级见 §9：Wayland、无合成器 → 退出并提示；无托盘宿主 → 降级运行（只剩热键 + ini，stderr 提示一次）；
//! 不替代指针、不检测忙碌指针、确认弹窗不可达、警告有 notify-send 才显示；菜单打开期间动画继续（宿主自己弹菜单）。
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::os::unix::io::AsRawFd;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{CheckmarkItem, Submenu};
use ksni::{Icon, MenuItem as KMenuItem, ToolTip, Tray};
use x11rb::connection::Connection;
use x11rb::protocol::randr;
use x11rb::protocol::shape::{self, SK, SO};
use x11rb::protocol::xinput::{self, EventMask, XIEventMask};
use x11rb::protocol::xproto::{self, AtomEnum, ColormapAlloc, ConfigureWindowAux, CreateGCAux, CreateWindowAux, ImageFormat, KeyButMask, StackMode, VisualClass, WindowClass};
use x11rb::protocol::Event as XEvent;
use x11rb::rust_connection::RustConnection;

use super::icon;
use super::unix_audio;
use super::{ini::Ini, take_events, Desktop, Event, Flow, Frame, Hotkey, InitError, Input, MenuItem, PcmSink};

/// XI2 的 XIAllMasterDevices（XInput2.h：XIAllDevices 0，XIAllMasterDevices 1）。
const XI_ALL_MASTER_DEVICES: u16 = 1;
/// XF86AudioRaiseVolume / LowerVolume / Mute。
const XF86_RAISE: u32 = 0x1008FF13;
const XF86_LOWER: u32 = 0x1008FF11;
const XF86_MUTE: u32 = 0x1008FF12;

static HOTKEYS: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());

thread_local! {
    static DESK: Cell<isize> = const { Cell::new(0) };
    static HANDLER: Cell<Option<*mut dyn FnMut(&mut dyn Desktop, Event) -> Flow>> = const { Cell::new(None) };
    static IN_HANDLER: Cell<bool> = const { Cell::new(false) };
    static QUEUED: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
}

fn desktop_ptr() -> Option<*mut LinuxDesktop> {
    let desk = DESK.get();
    (desk != 0).then(|| desk as *mut LinuxDesktop)
}

fn deliver(ev: Event) {
    if IN_HANDLER.get() {
        QUEUED.with(|q| q.borrow_mut().push_back(ev));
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
        deliver(next);
    }
}

fn hotkey_id(crate_id: u32) -> Option<u32> {
    HOTKEYS.lock().unwrap_or_else(|p| p.into_inner()).iter().find(|(c, _)| *c == crate_id).map(|(_, ours)| *ours)
}

fn key_code(key: char) -> Option<Code> {
    Some(match key.to_ascii_uppercase() {
        'A' => Code::KeyA, 'B' => Code::KeyB, 'C' => Code::KeyC, 'D' => Code::KeyD, 'E' => Code::KeyE, 'F' => Code::KeyF,
        'G' => Code::KeyG, 'H' => Code::KeyH, 'I' => Code::KeyI, 'J' => Code::KeyJ, 'K' => Code::KeyK, 'L' => Code::KeyL,
        'M' => Code::KeyM, 'N' => Code::KeyN, 'O' => Code::KeyO, 'P' => Code::KeyP, 'Q' => Code::KeyQ, 'R' => Code::KeyR,
        'S' => Code::KeyS, 'T' => Code::KeyT, 'U' => Code::KeyU, 'V' => Code::KeyV, 'W' => Code::KeyW, 'X' => Code::KeyX,
        'Y' => Code::KeyY, 'Z' => Code::KeyZ,
        _ => return None,
    })
}

fn xerr(error: impl std::fmt::Display) -> InitError { InitError::Other(error.to_string()) }

/// 发请求 + 取回复：把 ConnectionError 并进 ReplyError，省掉每处 and_then 的类型拼接。
fn reply<T: x11rb::x11_utils::TryParse>(cookie: Result<x11rb::cookie::Cookie<'_, RustConnection, T>, x11rb::errors::ConnectionError>) -> Result<T, x11rb::errors::ReplyError> {
    match cookie { Ok(cookie) => cookie.reply(), Err(error) => Err(error.into()) }
}

/// X 连接与覆盖层窗口（§5.3）：32 位 TrueColor 视觉、override_redirect、空输入区域（点击穿透）、自建 colormap。
struct Overlay {
    conn: RustConnection,
    root: u32,
    wid: u32,
    gc: u32,
    colormap: u32,
    root_size: (i32, i32, i32, i32),
    /// RRGetMonitors 的矩形，启动时取一次（热插拔不跟踪，与 Windows 现状每次 MonitorFromPoint 不同但省掉每拍一次往返）。
    monitors: Vec<(i32, i32, i32, i32)>,
    xi2: bool,
}

impl Overlay {
    fn open() -> Result<Self, InitError> {
        let (conn, screen) = x11rb::connect(None).map_err(|_| InitError::Unsupported("无法连接 X 服务器：DISPLAY 未设置或不是 X11 会话 / cannot connect to the X server (no DISPLAY or not an X11 session)"))?;
        let no_visual = || InitError::Unsupported("X 服务器没有 32 位 TrueColor 视觉 / no 32-bit TrueColor visual");
        let (root, root_w, root_h, visual_id) = {
            let info = conn.setup().roots.get(screen).ok_or_else(|| InitError::Other("no such screen".into()))?;
            let depth = info.allowed_depths.iter().find(|d| d.depth == 32).ok_or_else(no_visual)?;
            let visual = depth.visuals.iter().find(|v| v.class == VisualClass::TRUE_COLOR).ok_or_else(no_visual)?;
            (info.root, info.width_in_pixels, info.height_in_pixels, visual.visual_id)
        };
        // 无合成器：32 位 ARGB 窗口的透明区会画成黑块，直接拒绝（§5.2）。
        let atom = xproto::intern_atom(&conn, false, format!("_NET_WM_CM_S{screen}").as_bytes()).map_err(xerr)?.reply().map_err(xerr)?.atom;
        let owner = xproto::get_selection_owner(&conn, atom).map_err(xerr)?.reply().map_err(xerr)?.owner;
        if owner == x11rb::NONE {
            return Err(InitError::Unsupported("没有合成器：透明覆盖层无法显示 / no compositor: the transparent overlay cannot be drawn"));
        }
        let colormap = conn.generate_id().map_err(xerr)?;
        xproto::create_colormap(&conn, ColormapAlloc::NONE, colormap, root, visual_id).map_err(xerr)?.check().map_err(xerr)?;
        let wid = conn.generate_id().map_err(xerr)?;
        xproto::create_window(&conn, 32, wid, root, 0, 0, 1, 1, 0, WindowClass::INPUT_OUTPUT, visual_id,
            &CreateWindowAux::new().override_redirect(1u32).colormap(colormap).background_pixel(0u32).border_pixel(0u32))
            .map_err(xerr)?.check().map_err(xerr)?;
        // 清空输入区域：点击穿透。XShape 是纯协议请求，没有合成器时也无害。
        let rectangles: [xproto::Rectangle; 0] = [];
        shape::rectangles(&conn, SO::SET, SK::INPUT, xproto::ClipOrdering::UNSORTED, wid, 0, 0, &rectangles).map_err(xerr)?.check().map_err(xerr)?;
        let gc = conn.generate_id().map_err(xerr)?;
        xproto::create_gc(&conn, gc, wid, &CreateGCAux::new().graphics_exposures(0u32)).map_err(xerr)?.check().map_err(xerr)?;
        conn.flush().map_err(xerr)?;
        let monitors = randr::get_monitors(&conn, root, true).ok().and_then(|c| c.reply().ok()).map(|r| r.monitors).unwrap_or_default().iter()
            .map(|m| (m.x as i32, m.y as i32, m.x as i32 + m.width as i32, m.y as i32 + m.height as i32)).collect();
        Ok(Overlay { conn, root, wid, gc, colormap, root_size: (0, 0, root_w as i32, root_h as i32), monitors, xi2: false })
    }

    fn xi2(&mut self) -> bool {
        if self.xi2 { return true; }
        let ok = (|| -> Result<bool, Box<dyn std::error::Error>> {
            let reply = xinput::xi_query_version(&self.conn, 2, 0)?.reply()?;
            Ok(reply.major_version >= 2)
        })()
        .unwrap_or(false);
        self.xi2 = ok;
        ok
    }

    /// XISelectEvents(root, XIAllMasterDevices, RawButtonPress | RawButtonRelease)；空 mask = 取消订阅。
    fn select_raw_buttons(&self, mask: Vec<XIEventMask>) -> Result<(), InitError> {
        let masks = [EventMask { deviceid: XI_ALL_MASTER_DEVICES, mask }];
        xinput::xi_select_events(&self.conn, self.root, &masks).map_err(xerr)?.check().map_err(xerr)
    }

    /// 每帧两个请求都不等回复（§5.3）：ConfigureWindow 把窗口改到帧大小并抬到顶层（override-redirect 窗口每帧重抬，盖过新映射的普通窗口），再 PutImage。
    fn present(&self, frame: Frame<'_>, x: i32, y: i32) -> Result<(), InitError> {
        let (w, h) = (frame.width as i32, frame.height as i32);
        xproto::configure_window(&self.conn, self.wid, &ConfigureWindowAux::new().x(x).y(y).width(w as u32).height(h as u32).stack_mode(StackMode::ABOVE)).map_err(xerr)?;
        if frame.stride == frame.width * 4 {
            xproto::put_image(&self.conn, ImageFormat::Z_PIXMAP, self.wid, self.gc, frame.width as u16, frame.height as u16, 0, 0, 0, 32, frame.pixels).map_err(xerr)?;
        } else {
            let row = frame.width as usize * 4;
            let mut packed = Vec::with_capacity(row * frame.height as usize);
            for r in 0..frame.height as usize { packed.extend_from_slice(&frame.pixels[r * frame.stride as usize..r * frame.stride as usize + row]); }
            xproto::put_image(&self.conn, ImageFormat::Z_PIXMAP, self.wid, self.gc, frame.width as u16, frame.height as u16, 0, 0, 0, 32, &packed).map_err(xerr)?;
        }
        self.conn.flush().map_err(xerr)
    }

    fn map(&self) { let _ = xproto::map_window(&self.conn, self.wid); let _ = self.conn.flush(); }
    fn unmap(&self) { let _ = xproto::unmap_window(&self.conn, self.wid); let _ = self.conn.flush(); }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        let _ = xproto::unmap_window(&self.conn, self.wid);
        let _ = xproto::destroy_window(&self.conn, self.wid);
        let _ = xproto::free_colormap(&self.conn, self.colormap);
        let _ = self.conn.flush();
    }
}

/// StatusNotifierItem 托盘（§5.5）：菜单是快照（推模型），宿主自己弹；左键 Activate → TrayClick；没有 TrayMenu 事件。
struct TrayShared { icon: Vec<u8>, tip: String, menu: Vec<MenuItem> }
struct TrayState { shared: Arc<Mutex<TrayShared>> }

impl Tray for TrayState {
    fn id(&self) -> String { "MeowFollow".into() }
    fn title(&self) -> String { self.shared.lock().map(|s| s.tip.clone()).unwrap_or_default() }
    fn icon_pixmap(&self) -> Vec<Icon> {
        let icon = self.shared.lock().map(|s| s.icon.clone()).unwrap_or_default();
        vec![Icon { width: 32, height: 32, data: icon }]
    }
    fn tool_tip(&self) -> ToolTip {
        ToolTip { icon_name: String::new(), icon_pixmap: Vec::new(), title: self.title(), description: String::new() }
    }
    fn menu(&self) -> Vec<KMenuItem<Self>> {
        let snapshot = self.shared.lock().map(|s| s.menu.clone()).unwrap_or_default();
        convert_menu(&snapshot)
    }
    fn activate(&mut self, _x: i32, _y: i32, _token: Option<String>) { super::post(Event::TrayClick); }
}

fn convert_menu(items: &[MenuItem]) -> Vec<KMenuItem<TrayState>> {
    items.iter().map(|item| match item {
        MenuItem::Separator => KMenuItem::Separator,
        MenuItem::Item { id, label, checked, enabled } => {
            let id = *id;
            CheckmarkItem {
                label: label.clone(), checked: *checked, enabled: *enabled,
                activate: Box::new(move |_: &mut TrayState, _: Option<String>| super::post(Event::Menu(id))),
                ..Default::default()
            }.into()
        },
        MenuItem::Sub { label, items } => Submenu { label: label.clone(), submenu: convert_menu(items), ..Default::default() }.into(),
    }).collect()
}

fn config_home() -> std::path::PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))
        .unwrap_or_else(std::env::temp_dir)
}

pub(super) fn settings_dir() -> std::path::PathBuf {
    config_home().join("MeowFollow")
}

fn notify_send(args: &[&str]) -> bool {
    match Command::new("notify-send").args(args).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        Ok(mut child) => { std::thread::spawn(move || { let _ = child.wait(); }); true }
        Err(_) => false,
    }
}

pub struct LinuxDesktop {
    x: Overlay,
    tray: Option<Handle<TrayState>>,
    shared: Arc<Mutex<TrayShared>>,
    manager: Option<GlobalHotKeyManager>,
    wheel: Arc<AtomicI32>,
    live: bool,
    volume_keys: Vec<(u8, u8)>,
    scale: f32,
    ini: Ini,
    prev_buttons: u32,
    exiting: bool,
}

impl LinuxDesktop {
    fn refresh_tray(&self) {
        if let Some(handle) = &self.tray { let _ = handle.update(|_| {}); }
    }

    /// XQueryPointer 的 mask：Button1 → 左(1)、Button3 → 右(2)、Button2 → 中(4)，位序与 Windows 一致。
    fn buttons_from_mask(mask: KeyButMask) -> u32 {
        (mask.contains(KeyButMask::BUTTON1) as u32) | (mask.contains(KeyButMask::BUTTON3) as u32) << 1 | (mask.contains(KeyButMask::BUTTON2) as u32) << 2
    }

    /// Xft.dpi:\t<N> 解析自 root 的 RESOURCE_MANAGER；没有就 1.0。
    fn scale_from_resources(conn: &RustConnection, root: u32) -> f32 {
        let Ok(reply) = reply(xproto::get_property(conn, false, root, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, 0, 65536)) else { return 1.0 };
        let text = String::from_utf8_lossy(&reply.value);
        let Some(rest) = text.split("Xft.dpi:").nth(1) else { return 1.0 };
        let digits: String = rest.trim_start().chars().take_while(|c| c.is_ascii_digit()).collect();
        digits.parse::<f32>().map(|dpi| (dpi / 96.0).max(1.0)).unwrap_or(1.0)
    }

    /// 当前键盘映射里映射到 XF86AudioRaiseVolume / LowerVolume / Mute 的键码（缓存），每拍 QueryKeymap 查位。
    fn find_volume_keys(conn: &RustConnection) -> Vec<(u8, u8)> {
        let setup = conn.setup();
        let (first, last) = (setup.min_keycode, setup.max_keycode);
        let count = last.wrapping_sub(first).wrapping_add(1);
        let Ok(reply) = reply(xproto::get_keyboard_mapping(conn, first, count)) else { return Vec::new() };
        let per = reply.keysyms_per_keycode.max(1) as usize;
        let mut out = Vec::new();
        for (i, chunk) in reply.keysyms.chunks(per).enumerate() {
            let bit = if chunk.contains(&XF86_RAISE) { 1 } else if chunk.contains(&XF86_LOWER) { 2 } else if chunk.contains(&XF86_MUTE) { 4 } else { continue };
            out.push((first.wrapping_add(i as u8), bit));
        }
        out
    }
}

impl Desktop for LinuxDesktop {
    fn run(&mut self, handler: &mut dyn FnMut(&mut dyn Desktop, Event) -> Flow) {
        DESK.with(|d| d.set(self as *mut LinuxDesktop as isize));
        // 借用只在 run() 存活期有效：擦掉生命周期存进 thread_local，退出 run() 置回 None。
        let handler: &'static mut dyn FnMut(&mut dyn Desktop, Event) -> Flow = unsafe { std::mem::transmute(handler) };
        HANDLER.with(|h| h.set(Some(handler as *mut dyn FnMut(&mut dyn Desktop, Event) -> Flow)));
        IN_HANDLER.with(|c| c.set(false));
        QUEUED.with(|q| q.borrow_mut().clear());
        self.exiting = false;
        let mut next_tick = Instant::now();
        while !self.exiting {
            // 节拍源不是定时器中断：睡到下一拍（≤15 ms）；空闲时 20 ms 一轮。
            let now = Instant::now();
            if self.live {
                if now >= next_tick {
                    next_tick = now + Duration::from_millis(15);
                    deliver(Event::Tick);
                } else { std::thread::sleep((next_tick - now).min(Duration::from_millis(15))); }
            } else {
                std::thread::sleep(Duration::from_millis(20));
            }
            for ev in take_events() {
                deliver(ev);
                if self.exiting { break; }
            }
            if self.exiting { break; }
            // XInput2 raw button 事件：detail 4/5 纵滚 ±，7/6 横滚 ±。
            loop {
                match self.x.conn.poll_for_event() {
                    Ok(Some(XEvent::XinputRawButtonPress(event))) => {
                        let delta = match event.detail { 4 | 7 => 120, 5 | 6 => -120, _ => 0 };
                        if delta != 0 { self.wheel.store(delta, Relaxed); }
                    }
                    Ok(Some(_)) => continue,
                    Ok(None) => break,
                    Err(error) => { eprintln!("X connection lost: {error}"); self.exiting = true; break; }
                }
            }
        }
        HANDLER.with(|h| h.set(None));
        QUEUED.with(|q| q.borrow_mut().clear());
        DESK.with(|d| d.set(0));
    }

    fn present(&mut self, frame: Frame<'_>, x: i32, y: i32) -> bool { self.x.present(frame, x, y).is_ok() }

    fn show(&mut self) { self.x.map(); }
    fn hide(&mut self) { self.x.unmap(); }

    /// 打开 15 ms 节拍；XI2 可用则订阅 raw button 事件（滚轮），不可用则滚轮不响应、其余照常。
    fn input_start(&mut self) -> bool {
        self.wheel.store(0, Relaxed);
        self.prev_buttons = reply(xproto::query_pointer(&self.x.conn, self.x.root)).ok().map(|r| Self::buttons_from_mask(r.mask)).unwrap_or(0);
        if self.x.xi2() && self.x.select_raw_buttons(vec![XIEventMask::RAW_BUTTON_PRESS | XIEventMask::RAW_BUTTON_RELEASE]).is_err() { self.x.xi2 = false; }
        self.live = true;
        true
    }

    fn input_stop(&mut self) -> bool {
        self.live = false;
        self.wheel.store(0, Relaxed);
        if self.x.xi2 && self.x.select_raw_buttons(Vec::new()).is_err() { self.x.xi2 = false; }
        self.x.unmap();
        true
    }

    fn read_input(&mut self) -> Option<Input> {
        let reply = reply(xproto::query_pointer(&self.x.conn, self.x.root)).ok()?;
        let buttons = Self::buttons_from_mask(reply.mask);
        let pressed = buttons & !self.prev_buttons;
        self.prev_buttons = buttons;
        Some(Input { cursor: (reply.root_x as i32, reply.root_y as i32), buttons, pressed, wheel: self.wheel.swap(0, Relaxed) })
    }

    fn volume_keys(&self) -> u8 {
        let Ok(reply) = reply(xproto::query_keymap(&self.x.conn)) else { return 0 };
        self.volume_keys.iter().filter(|(kc, _)| reply.keys[(kc >> 3) as usize] >> (kc & 7) & 1 != 0).fold(0u8, |mask, (_, bit)| mask | bit)
    }

    /// 不做：X11 的指针由各窗口自己设，没有全局「当前指针」（§9）。
    fn busy_cursor(&self) -> bool { false }
    fn scale_factor(&self) -> f32 { self.scale }

    /// 启动时缓存的显示器矩形里包含点的那块；找不到回退 root 整屏。
    fn screen_bounds(&self, point: (i32, i32)) -> (i32, i32, i32, i32) {
        for &(x, y, right, bottom) in &self.x.monitors {
            if point.0 >= x && point.0 < right && point.1 >= y && point.1 < bottom { return (x, y, right, bottom); }
        }
        self.x.root_size
    }

    fn register_hotkey(&mut self, hotkey: Hotkey) -> bool {
        let Some(manager) = self.manager.as_ref() else { return false };
        let mut mods = Modifiers::empty();
        if hotkey.ctrl { mods |= Modifiers::CONTROL; }
        if hotkey.alt { mods |= Modifiers::ALT; }
        if hotkey.shift { mods |= Modifiers::SHIFT; }
        if hotkey.cmd_or_win { mods |= Modifiers::META; }
        let Some(code) = key_code(hotkey.key) else { return false };
        let key = HotKey::new(Some(mods), code);
        let crate_id = key.id();
        if manager.register(key).is_err() { return false }
        HOTKEYS.lock().unwrap_or_else(|p| p.into_inner()).push((crate_id, hotkey.id));
        true
    }

    /// 裁头脸框 (11,12,74,74) → 32×32 ARGB32（A,R,G,B 字节），Handle::update 让宿主重新拉。
    fn set_tray_icon(&mut self, rgba: &[u8], width: u32, _height: u32) {
        let face = icon::crop(rgba, width as usize, 32);
        if let Ok(mut shared) = self.shared.lock() { shared.icon = icon::argb32(&face); }
        self.refresh_tray();
    }

    fn set_tray_tooltip(&mut self, text: &str) {
        if let Ok(mut shared) = self.shared.lock() { shared.tip = text.to_string(); }
        self.refresh_tray();
    }

    fn set_menu(&mut self, items: Vec<MenuItem>) {
        if let Ok(mut shared) = self.shared.lock() { shared.menu = items; }
        self.refresh_tray();
    }

    /// 宿主自己弹 D-Bus 菜单，没有 TrayMenu 事件：空操作。
    fn popup_menu(&mut self) {}

    /// 有 notify-send 就发系统通知，否则 stderr。
    fn notify(&mut self, title: &str, body: &str) {
        if !notify_send(&["-a", "MeowFollow", title, body]) { eprintln!("{title}: {body}"); }
    }

    /// 写 / 删 $XDG_CONFIG_HOME/autostart/MeowFollow.desktop；写不了 → false。
    fn set_autostart(&mut self, on: bool) -> bool {
        let path = config_home().join("autostart").join("MeowFollow.desktop");
        if !on { return std::fs::remove_file(&path).is_ok() || !path.exists(); }
        let Ok(exe) = std::env::current_exe() else { return false };
        let Some(parent) = path.parent() else { return false };
        if std::fs::create_dir_all(parent).is_err() { return false; }
        let content = format!("[Desktop Entry]\nType=Application\nName=MeowFollow\nExec=\"{}\"\nX-GNOME-Autostart-enabled=true\n", exe.display());
        std::fs::write(&path, content).is_ok()
    }

    /// $XDG_CONFIG_HOME/MeowFollow/meowfollow.ini（无 XDG_CONFIG_HOME → ~/.config）。
    fn try_get_setting(&self, key: &str, default: i32) -> std::io::Result<i32> { self.ini.get(key, default) }
    fn set_setting(&mut self, key: &str, value: i32) {
        if let Some(parent) = self.ini.path().parent() { let _ = std::fs::create_dir_all(parent); }
        self.ini.set(key, value);
    }

    /// 不做（X11 指针由各窗口自己设，§9）。
    fn supports_pointer_replace(&self) -> bool { false }
    fn pointer_replace(&mut self, on: bool) -> bool { !on }
    fn restore_default_pointers(&mut self) {}
}

impl Drop for LinuxDesktop {
    fn drop(&mut self) {
        if let Some(handle) = &self.tray { handle.shutdown().wait(); }
    }
}

// ── 工厂 ────────────────────────────────────────────────────────────

pub struct InstanceGuard { _file: std::fs::File }

/// 系统显示语言（i18n「跟随系统」）：LC_ALL → LANG → LANGUAGE，首个非空且以 zh 开头 → true。
pub fn system_prefers_chinese() -> bool {
    ["LC_ALL", "LANG", "LANGUAGE"].iter().filter_map(|name| std::env::var(name).ok()).find(|v| !v.trim().is_empty())
        .is_some_and(|v| v.to_ascii_lowercase().starts_with("zh"))
}

/// flock：${XDG_RUNTIME_DIR}/MeowFollow.lock，无 XDG_RUNTIME_DIR → /tmp/MeowFollow-$UID.lock。
pub fn single_instance() -> Option<InstanceGuard> {
    let path = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()).map(|d| std::path::PathBuf::from(d).join("MeowFollow.lock"))
        .unwrap_or_else(|| std::env::temp_dir().join(format!("MeowFollow-{}.lock", unsafe { libc::getuid() })));
    let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path).ok()?;
    let ok = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
    ok.then_some(InstanceGuard { _file: file })
}

/// §5.2 会话检测先于一切：Wayland / 无 DISPLAY / 无合成器 → Err(Unsupported)。托盘起不来 → Ok，降级运行（只剩热键 + ini）。
pub fn desktop(icon: &[u8], icon_width: u32, _icon_height: u32, tip: &str) -> Result<Box<dyn Desktop>, InitError> {
    let wayland = std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t.eq_ignore_ascii_case("wayland"));
    let has_display = std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty());
    let has_wayland_display = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    if wayland || (has_wayland_display && !has_display) {
        return Err(InitError::Unsupported("Wayland 会话不支持：请在登录时选择 Xorg 会话 / Wayland sessions are not supported; choose Xorg at login (GNOME 41+/Fedora 41+ without an Xorg session are not supported yet)"));
    }
    let mut x = Overlay::open()?;
    let scale = LinuxDesktop::scale_from_resources(&x.conn, x.root);
    let volume_keys = LinuxDesktop::find_volume_keys(&x.conn);
    x.xi2();
    let face = icon::crop(icon, icon_width as usize, 32);
    let shared: Arc<Mutex<TrayShared>> = Arc::new(Mutex::new(TrayShared { icon: icon::argb32(&face), tip: tip.to_string(), menu: Vec::new() }));
    let tray = match (TrayState { shared: shared.clone() }).spawn() {
        Ok(handle) => Some(handle),
        Err(error) => { eprintln!("托盘不可用（无 StatusNotifierWatcher / 无 D-Bus 会话）：只剩热键和 ini。/ tray unavailable ({error}); hotkeys and ini only"); None }
    };
    let manager = GlobalHotKeyManager::new().ok();
    GlobalHotKeyEvent::set_event_handler(Some(|event: GlobalHotKeyEvent| {
        // X11 后端在自己的线程上回调：进邮箱，run() 每轮排空。
        if event.state == HotKeyState::Pressed {
            if let Some(id) = hotkey_id(event.id) { super::post(Event::Hotkey(id)); }
        }
    }));
    let ini = Ini::new(settings_dir().join("meowfollow.ini"));
    Ok(Box::new(LinuxDesktop { x, tray, shared, manager, wheel: Arc::new(AtomicI32::new(0)), live: false,
        volume_keys, scale, ini, prev_buttons: 0, exiting: false }))
}

/// run() 每轮排空邮箱，唤醒不需要额外动作。
pub fn wake() {}

/// 有 notify-send 就显示，否则 stderr。confirm 恒 false（只有指针恢复用它，Linux 没有该菜单项）。
pub fn alert(text: &str) {
    if !notify_send(&["-a", "MeowFollow", crate::i18n::app(), text]) { eprintln!("{}: {text}", crate::i18n::app()); }
}
pub fn confirm(_text: &str) -> bool { false }

pub fn open_url(url: &str) {
    match Command::new("xdg-open").arg(url).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        Ok(mut child) => { std::thread::spawn(move || { let _ = child.wait(); }); }
        Err(_) => eprintln!("open {url} (xdg-open not found)"),
    }
}

/// 在音频线程调用；无音频设备 → None。
pub fn pcm_sink() -> Option<Box<dyn PcmSink>> { unix_audio::sink() }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_map_to_key_codes_and_others_do_not() {
        assert_eq!(key_code('S'), Some(Code::KeyS));
        assert_eq!(key_code('q'), Some(Code::KeyQ));
        assert_eq!(key_code('1'), None);
    }

    #[test]
    fn menu_snapshot_converts_to_sni_items() {
        let items = vec![
            MenuItem::Item { id: 1, label: "显示".into(), checked: true, enabled: true },
            MenuItem::Sub { label: "品种".into(), items: vec![MenuItem::Item { id: 40, label: "橘白".into(), checked: false, enabled: true }] },
            MenuItem::Separator,
        ];
        let converted = convert_menu(&items);
        assert_eq!(converted.len(), 3);
        assert!(matches!(converted[0], KMenuItem::Checkmark(_)));
        assert!(matches!(converted[1], KMenuItem::Submenu(_)));
        assert!(matches!(converted[2], KMenuItem::Separator));
    }
}
