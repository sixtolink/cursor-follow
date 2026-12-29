//! macOS 平台层（objc2 0.6 系 + global-hotkey 0.11 + cpal 0.18），按 docs/架构/平台抽象层.md §4 实现。
//! 主线程：NSApplication 事件循环；Tick 来自 input_start 创建的 15 ms NSTimer（只进 default run loop mode，菜单跟踪与
//! NSAlert 模态期间不触发）；后台线程的事件经 platform::post() 进邮箱，由常驻 50 ms 的 NSTimer 排空后派发。
//! 做不到 / 降级见 §9：不替代指针、不检测忙碌指针、托盘用模板图（无毛色）、不在 .app 包里时开机自启返回 false。
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::os::unix::io::AsRawFd;
use std::ptr::{null, NonNull};
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use block2::RcBlock;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSApplicationActivationPolicy, NSBackingStoreType,
    NSColor, NSControlStateValueOff, NSControlStateValueOn, NSEvent, NSEventMask, NSEventModifierFlags, NSEventType,
    NSImage, NSMenu, NSMenuItem, NSScreen, NSStatusBar, NSStatusBarButton, NSStatusItem, NSView,
    NSVariableStatusItemLength, NSWindow, NSWindowCollectionBehavior, NSWindowLevel, NSWindowStyleMask, NSWorkspace,
};
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGEventSource, CGEventSourceStateID, CGImage,
    CGImageAlphaInfo, CGImageByteOrderInfo, CGWindowLevelKey, CGWindowLevelForKey,
};
use objc2_core_foundation::{CFData, CFRetained, CFType, CGFloat};
use objc2_foundation::{NSActivityOptions, NSAutoreleasePool, NSLocale, NSPoint, NSProcessInfo, NSRect, NSSize, NSTimer, NSString, NSURL};
use objc2_quartz_core::CALayer;
use objc2_service_management::SMAppService;

use super::icon;
use super::unix_audio;
use super::{ini::Ini, take_events, Desktop, Event, Flow, Frame, Hotkey, InitError, Input, MenuItem, PcmSink};

// 托盘动作的目标类：左键 → TrayClick，右键 → TrayMenu；菜单项 → Menu(tag)。
define_class!(
    #[unsafe(super(NSObject))]
    #[name = "MeowFollowMenuTarget"]
    #[thread_kind = MainThreadOnly]
    #[ivars = ()]
    struct MenuTarget;

    impl MenuTarget {
        #[unsafe(method(onTrayClick:))]
        fn on_tray_click(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            let right = NSApplication::sharedApplication(mtm).currentEvent()
                .is_some_and(|e| e.r#type() == NSEventType::RightMouseUp);
            deliver(if right { Event::TrayMenu } else { Event::TrayClick });
        }

        #[unsafe(method(onItem:))]
        fn on_item(&self, sender: &NSMenuItem) { deliver(Event::Menu(sender.tag() as u32)); }
    }
);

impl MenuTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

/// global-hotkey 的 id 是 (mods << 16 | code) 算出来的，与我们传给 main 的 HotkeyId 建一张全局映射。
static HOTKEYS: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());

thread_local! {
    static DESK: Cell<isize> = const { Cell::new(0) };
    static HANDLER: Cell<Option<*mut dyn FnMut(&mut dyn Desktop, Event) -> Flow>> = const { Cell::new(None) };
    static IN_HANDLER: Cell<bool> = const { Cell::new(false) };
    static QUEUED: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
}

fn desktop_ptr() -> Option<*mut MacDesktop> {
    let desk = DESK.get();
    (desk != 0).then(|| desk as *mut MacDesktop)
}

/// handler 执行期间（菜单跟踪、NSAlert 模态）再进来的事件排队，返回后依序派发。
fn deliver(ev: Event) {
    if IN_HANDLER.get() {
        QUEUED.with(|q| q.borrow_mut().push_back(ev));
        return;
    }
    let (Some(desk), Some(handler)) = (desktop_ptr(), HANDLER.get()) else { return };
    IN_HANDLER.set(true);
    let flow = unsafe { (*handler)(&mut *desk, ev) };
    IN_HANDLER.set(false);
    if flow == Flow::Exit { unsafe { (*desk).request_stop(); } }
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

/// 预乘 BGRA（内存里 B,G,R,A）= kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little（§4.2）。
fn bitmap_info() -> CGBitmapInfo {
    CGBitmapInfo(CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0)
}

/// 直通 RGBA 的托盘头像 → 36×36 像素（18pt @2x）的 CGImage。
fn cg_image(pixels: &[u8], width: usize, height: usize, stride: usize) -> Option<CFRetained<CGImage>> {
    let data = CFData::from_bytes(pixels);
    let provider = CGDataProvider::with_cf_data(Some(&data))?;
    let space = CGColorSpace::new_device_rgb()?;
    unsafe {
        CGImage::new(width, height, 8, 32, stride, Some(&space), bitmap_info(), Some(&provider), null(), true, CGColorRenderingIntent::RenderingIntentDefault)
    }
}

/// 模板图：裁头脸框 (11,12,74,74) → 36×36 像素 → NSImage(18pt) + setTemplate(true)，随菜单栏明暗自动反色，看不到毛色（§9）。
fn template_image(rgba: &[u8], width: usize, mtm: MainThreadMarker) -> Option<Retained<NSImage>> {
    let face = icon::crop(rgba, width, 36);
    let pixels = icon::premultiplied_bgra(&face);
    let cg = cg_image(&pixels, 36, 36, 144)?;
    let image: Retained<NSImage> = NSImage::initWithCGImage_size(mtm.alloc::<NSImage>(), &cg, NSSize::new(18.0, 18.0));
    image.setTemplate(true);
    Some(image)
}

fn build_menu(mtm: MainThreadMarker, items: &[MenuItem], target: &MenuTarget) -> Retained<NSMenu> {
    // objc2 的 init 族方法是带 `this: Allocated<Self>` 的关联函数（arbitrary self types 未稳定），写成 Type::init(alloc, …)。
    let menu: Retained<NSMenu> = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    let empty = NSString::from_str("");
    for item in items {
        match item {
            MenuItem::Separator => { menu.addItem(&NSMenuItem::separatorItem(mtm)); }
            MenuItem::Item { id, label, checked, enabled } => {
                let title = NSString::from_str(label);
                let entry: Retained<NSMenuItem> = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(mtm.alloc::<NSMenuItem>(), &title, Some(sel!(onItem:)), &empty) };
                unsafe { entry.setTarget(Some(target.as_ref())) };
                entry.setTag(*id as isize);
                entry.setState(if *checked { NSControlStateValueOn } else { NSControlStateValueOff });
                entry.setEnabled(*enabled);
                menu.addItem(&entry);
            }
            MenuItem::Sub { label, items } => {
                let title = NSString::from_str(label);
                let entry: Retained<NSMenuItem> = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(mtm.alloc::<NSMenuItem>(), &title, None, &empty) };
                entry.setSubmenu(Some(&build_menu(mtm, items, target)));
                menu.addItem(&entry);
            }
        }
    }
    menu
}

fn app_support_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join("Library/Application Support/MeowFollow"))
}

pub(super) fn settings_dir() -> std::path::PathBuf {
    app_support_dir().unwrap_or_else(std::env::temp_dir)
}

fn show_alert(text: &str, confirm: bool) -> bool {
    let Some(mtm) = MainThreadMarker::new() else { eprintln!("{text}"); return false; };
    let app = NSApplication::sharedApplication(mtm);
    // macOS 14 起推荐 NSApp.activate（13 没有这个方法，LSMinimumSystemVersion 是 13.0，所以保留旧 API）。
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    let alert: Retained<NSAlert> = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(crate::i18n::app()));
    alert.setInformativeText(&NSString::from_str(text));
    alert.addButtonWithTitle(&NSString::from_str("OK"));
    if confirm { alert.addButtonWithTitle(&NSString::from_str("Cancel")); }
    alert.runModal() == NSAlertFirstButtonReturn
}

pub struct MacDesktop {
    mtm: MainThreadMarker,
    app: Retained<NSApplication>,
    win: Retained<NSWindow>,
    layer: Retained<CALayer>,
    scale: CGFloat,
    main_height_pt: CGFloat,
    item: Retained<NSStatusItem>,
    button: Retained<NSStatusBarButton>,
    target: Retained<MenuTarget>,
    menu: Vec<MenuItem>,
    timer: Option<Retained<NSTimer>>,
    housekeeping: Retained<NSTimer>,
    monitor: Option<Retained<AnyObject>>,
    wheel: Arc<AtomicI32>,
    manager: Option<GlobalHotKeyManager>,
    _activity: Retained<ProtocolObject<dyn NSObjectProtocol>>,
    ini: Ini,
    prev_buttons: u32,
    exiting: bool,
}

impl MacDesktop {
    fn request_stop(&mut self) {
        self.exiting = true;
        // -[NSApplication stop:] 要等下一个事件才返回：补投一个 ApplicationDefined 空事件唤醒循环（§3.3）。
        self.app.stop(None);
        let wake = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
            NSEventType::ApplicationDefined, NSPoint::new(0.0, 0.0), NSEventModifierFlags(0), 0.0, 0, None, 0, 0, 0);
        if let Some(wake) = wake { self.app.postEvent_atStart(&wake, false); }
    }

    /// AppKit 屏幕坐标是 pt、原点在主屏左下角、y 向上；我们的坐标是物理像素、主屏左上角、y 向下（§4.2）。
    fn to_appkit(&self, x: i32, y: i32) -> NSPoint {
        let scale = self.scale;
        NSPoint::new(x as CGFloat / scale, self.main_height_pt - y as CGFloat / scale)
    }

    fn physical_rect(&self, r: NSRect) -> (i32, i32, i32, i32) {
        let scale = self.scale;
        let left = (r.origin.x * scale).round() as i32;
        let top = ((self.main_height_pt - (r.origin.y + r.size.height)) * scale).round() as i32;
        (left, top, left + (r.size.width * scale).round() as i32, top + (r.size.height * scale).round() as i32)
    }
}

impl Desktop for MacDesktop {
    fn run(&mut self, handler: &mut dyn FnMut(&mut dyn Desktop, Event) -> Flow) {
        DESK.with(|d| d.set(self as *mut MacDesktop as isize));
        // 借用只在 run() 存活期有效：擦掉生命周期存进 thread_local，退出 run() 置回 None。
        let handler: &'static mut dyn FnMut(&mut dyn Desktop, Event) -> Flow = unsafe { std::mem::transmute(handler) };
        HANDLER.with(|h| h.set(Some(handler as *mut dyn FnMut(&mut dyn Desktop, Event) -> Flow)));
        IN_HANDLER.with(|c| c.set(false));
        QUEUED.with(|q| q.borrow_mut().clear());
        self.exiting = false;
        let _pool = unsafe { NSAutoreleasePool::new() };
        self.app.run();
        HANDLER.with(|h| h.set(None));
        QUEUED.with(|q| q.borrow_mut().clear());
        DESK.with(|d| d.set(0));
    }

    fn present(&mut self, frame: Frame<'_>, x: i32, y: i32) -> bool {
        let scale = self.scale;
        let bytes = (frame.height as usize - 1) * frame.stride as usize + frame.width as usize * 4;
        let Some(image) = cg_image(&frame.pixels[..bytes], frame.width as usize, frame.height as usize, frame.stride as usize) else { return false };
        let origin = self.to_appkit(x, y + frame.height as i32);
        let size = NSSize::new(frame.width as CGFloat / scale, frame.height as CGFloat / scale);
        let image_ref: &CGImage = &image;
        let cf: &CFType = image_ref;
        unsafe { self.layer.setContents(Some(cf.as_ref())) };
        self.win.setFrame_display(NSRect::new(origin, size), true);
        true
    }

    fn show(&mut self) { self.win.orderFrontRegardless(); }
    fn hide(&mut self) { self.win.orderOut(None); }

    /// 滚轮全局监视器（鼠标类事件，免权限；返回 nil 则滚轮不响应）+ 只进 default mode 的 15 ms NSTimer。
    fn input_start(&mut self) -> bool {
        self.wheel.store(0, Relaxed);
        self.prev_buttons = NSEvent::pressedMouseButtons() as u32 & 7;
        let tick = RcBlock::new(|_: NonNull<NSTimer>| deliver(Event::Tick));
        self.timer = Some(unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.015, true, &tick) });
        let wheel = self.wheel.clone();
        let scroll = RcBlock::new(move |event: NonNull<NSEvent>| {
            let event = unsafe { event.as_ref() };
            // 符号有意义、幅值无意义：纵轴优先，存成 Windows 同款的 ±120。
            let (dy, dx) = (event.scrollingDeltaY(), event.scrollingDeltaX());
            if dy != 0.0 { wheel.store(if dy > 0.0 { 120 } else { -120 }, Relaxed); }
            else if dx != 0.0 { wheel.store(if dx > 0.0 { 120 } else { -120 }, Relaxed); }
        });
        self.monitor = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(NSEventMask::ScrollWheel, &scroll);
        true
    }

    fn input_stop(&mut self) -> bool {
        if let Some(timer) = self.timer.take() { timer.invalidate(); }
        if let Some(monitor) = self.monitor.take() { unsafe { NSEvent::removeMonitor(&monitor) }; }
        self.wheel.store(0, Relaxed);
        self.win.orderOut(None);
        true
    }

    fn read_input(&mut self) -> Option<Input> {
        let loc = NSEvent::mouseLocation();
        let scale = self.scale;
        let cursor = ((loc.x * scale).round() as i32, ((self.main_height_pt - loc.y) * scale).round() as i32);
        // pressedMouseButtons 位序与 Windows 一致：bit0 左、bit1 右、bit2 中。
        let buttons = NSEvent::pressedMouseButtons() as u32 & 7;
        let pressed = buttons & !self.prev_buttons;
        self.prev_buttons = buttons;
        Some(Input { cursor, buttons, pressed, wheel: self.wheel.swap(0, Relaxed) })
    }

    /// CGEventSource::key_state(HIDSystemState, kVK_VolumeUp / Down / Mute = 72 / 73 / 74)：公开 API、只读、免权限。
    /// 首版产物上要验证一次；恒 false 则砍掉音量键喵叫，不另找权限方案（§4.3、§9）。
    fn volume_keys(&self) -> u8 {
        let key = |k: u16| CGEventSource::key_state(CGEventSourceStateID::HIDSystemState, k);
        key(72) as u8 | (key(73) as u8) << 1 | (key(74) as u8) << 2
    }

    /// 不做：NSCursor.currentSystem 无法可靠比对忙碌指针（§9）。
    fn busy_cursor(&self) -> bool { false }
    fn scale_factor(&self) -> f32 { self.scale as f32 }

    fn screen_bounds(&self, point: (i32, i32)) -> (i32, i32, i32, i32) {
        let p = self.to_appkit(point.0, point.1);
        // NSArray 的 iter()/IntoIterator 要 NSEnumerator feature；用 count()/objectAtIndex 即可。
        let screens = NSScreen::screens(self.mtm);
        for i in 0..screens.count() {
            let r = screens.objectAtIndex(i).frame();
            if p.x >= r.origin.x && p.x < r.origin.x + r.size.width && p.y >= r.origin.y && p.y < r.origin.y + r.size.height {
                return self.physical_rect(r);
            }
        }
        NSScreen::mainScreen(self.mtm).map(|s| self.physical_rect(s.frame())).unwrap_or((0, 0, 0, 0))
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
        if manager.register(key).is_err() { return false; }
        HOTKEYS.lock().unwrap_or_else(|p| p.into_inner()).push((crate_id, hotkey.id));
        true
    }

    /// 模板图：裁头脸框 (11,12,74,74) → 36×36 → NSImage(18pt) + setTemplate(true)，随菜单栏明暗自动反色，看不到毛色（§9）。
    fn set_tray_icon(&mut self, rgba: &[u8], width: u32, _height: u32) {
        if let Some(image) = template_image(rgba, width as usize, self.mtm) { self.button.setImage(Some(&image)); }
    }

    fn set_tray_tooltip(&mut self, text: &str) { self.button.setToolTip(Some(&NSString::from_str(text))); }

    fn set_menu(&mut self, items: Vec<MenuItem>) { self.menu = items; }

    /// 按快照建 NSMenu，弹在状态栏按钮下方，阻塞到菜单关闭；选中项经 onItem: 排队，handler 返回后派发。
    fn popup_menu(&mut self) {
        let menu = build_menu(self.mtm, &self.menu, &self.target);
        let view: &NSView = &self.button;
        menu.popUpMenuPositioningItem_atLocation_inView(None, NSPoint::new(0.0, 0.0), Some(view));
    }

    /// 没有系统通知中心封装（无 UNUserNotificationCenter 权限流程）：把新版本提示写进托盘提示文字，菜单项同步变「发现新版本…」。
    fn notify(&mut self, _title: &str, body: &str) { self.set_tray_tooltip(body); }

    /// SMAppService.mainAppService（macOS 13+）：不在 MeowFollow.app 包里运行时注册失败 → false，调用方弹 warn_autostart。
    fn set_autostart(&mut self, on: bool) -> bool {
        let service = unsafe { SMAppService::mainAppService() };
        let result = unsafe { if on { service.registerAndReturnError() } else { service.unregisterAndReturnError() } };
        match result {
            Ok(()) => true,
            Err(error) => { eprintln!("autostart: {error:?}"); false }
        }
    }

    /// ~/Library/Application Support/MeowFollow/MeowFollow.ini（§4.6）。
    fn try_get_setting(&self, key: &str, default: i32) -> std::io::Result<i32> { self.ini.get(key, default) }
    fn set_setting(&mut self, key: &str, value: i32) { self.ini.set(key, value); }

    /// 不做（macOS 不允许第三方替换全局指针，§9）。
    fn supports_pointer_replace(&self) -> bool { false }
    fn pointer_replace(&mut self, on: bool) -> bool { !on }
    fn restore_default_pointers(&mut self) {}
}

impl Drop for MacDesktop {
    fn drop(&mut self) {
        if let Some(timer) = &self.timer { timer.invalidate(); }
        self.housekeeping.invalidate();
        if let Some(monitor) = &self.monitor { unsafe { NSEvent::removeMonitor(monitor) }; }
        unsafe { self.button.setTarget(None) };
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
    }
}

// ── 工厂 ────────────────────────────────────────────────────────────

/// flock 守卫：进程崩溃自动释放；锁文件会残留（无害）。字段只用来持有 fd。
pub struct InstanceGuard { _file: std::fs::File }

/// 系统显示语言（i18n「跟随系统」）：NSLocale.preferredLanguages 首项以 zh 开头。
pub fn system_prefers_chinese() -> bool {
    NSLocale::preferredLanguages().firstObject().is_some_and(|lang| lang.hasPrefix(&NSString::from_str("zh")))
}

pub fn single_instance() -> Option<InstanceGuard> {
    let dir = app_support_dir()?;
    std::fs::create_dir_all(&dir).ok()?;
    let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(dir.join("MeowFollow.lock")).ok()?;
    let ok = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
    ok.then_some(InstanceGuard { _file: file })
}

pub fn desktop(icon: &[u8], icon_width: u32, _icon_height: u32, tip: &str) -> Result<Box<dyn Desktop>, InitError> {
    let Some(mtm) = MainThreadMarker::new() else { return Err(InitError::Other("desktop() must be called on the main thread".into())) };
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory); // 不进 Dock、不抢焦点
    app.finishLaunching();
    let main = NSScreen::mainScreen(mtm);
    let scale = main.as_ref().map(|s| s.backingScaleFactor()).filter(|s| *s > 0.0).unwrap_or(1.0);
    let main_height_pt = main.as_ref().map(|s| s.frame().size.height).unwrap_or(0.0);

    // 覆盖层（§4.2）：无样式窗口 + layer-backed 视图，点击穿透，置顶到 kCGMaximumWindowLevelKey，跨 Space 且盖在全屏 App 之上。
    let view: Retained<NSView> = NSView::initWithFrame(mtm.alloc::<NSView>(), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0, 1.0)));
    view.setWantsLayer(true);
    let layer = view.layer().ok_or_else(|| InitError::Other("NSView has no backing layer".into()))?;
    layer.setContentsScale(scale);
    layer.setOpaque(false);
    let win: Retained<NSWindow> = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(mtm.alloc::<NSWindow>(), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0, 1.0)), NSWindowStyleMask::Borderless, NSBackingStoreType::Buffered, false)
    };
    win.setContentView(Some(&view));
    win.setBackgroundColor(Some(&NSColor::clearColor()));
    win.setOpaque(false);
    win.setHasShadow(false);
    win.setIgnoresMouseEvents(true);
    win.setLevel(CGWindowLevelForKey(CGWindowLevelKey::MaximumWindowLevelKey) as NSWindowLevel);
    win.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::Stationary
        | NSWindowCollectionBehavior::IgnoresCycle | NSWindowCollectionBehavior::FullScreenAuxiliary);

    // 托盘（§4.4）：按钮挂 target/action，左右键都发；菜单由 popup_menu 按快照建。
    let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    let button = item.button(mtm).ok_or(InitError::TrayUnavailable)?;
    let target = MenuTarget::new(mtm);
    unsafe {
        button.setTarget(Some(target.as_ref()));
        button.setAction(Some(sel!(onTrayClick:)));
    }
    // 左右键都发 action（设计里的 button.setSendActionOn，AppKit 里实际是 cell 的 -sendActionOn:）。
    if let Some(cell) = button.cell() { let _ = cell.sendActionOn(NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp); }
    if let Some(image) = template_image(icon, icon_width as usize, mtm) { button.setImage(Some(&image)); }
    button.setToolTip(Some(&NSString::from_str(tip)));

    // App Nap：常驻活动 + Info.plist 的 NSAppSleepDisabled 双保险（§4.3）。
    let activity = NSProcessInfo::processInfo()
        .beginActivityWithOptions_reason(NSActivityOptions::UserInitiated, &NSString::from_str("MeowFollow animation"));

    // 热键（§4.8）：manager 必须在主线程创建；事件在主线程回调，直接派发，不在主线程就进邮箱。
    let manager = GlobalHotKeyManager::new().ok();
    GlobalHotKeyEvent::set_event_handler(Some(|event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            if let Some(id) = hotkey_id(event.id) {
                if MainThreadMarker::new().is_some() { deliver(Event::Hotkey(id)); } else { super::post(Event::Hotkey(id)); }
            }
        }
    }));

    // 常驻 50 ms 定时器：排空后台线程投递的事件邮箱（更新检查结果等），只进 default mode。
    let house = RcBlock::new(|_: NonNull<NSTimer>| { for ev in take_events() { deliver(ev); } });
    let housekeeping = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.05, true, &house) };

    let ini = Ini::new(settings_dir().join("MeowFollow.ini"));
    Ok(Box::new(MacDesktop {
        mtm, app, win, layer, scale, main_height_pt, item, button, target, menu: Vec::new(), timer: None, housekeeping,
        monitor: None, wheel: Arc::new(AtomicI32::new(0)), manager, _activity: activity, ini, prev_buttons: 0, exiting: false,
    }))
}

/// 常驻定时器会排空邮箱，唤醒不需要额外动作。
pub fn wake() {}

pub fn alert(text: &str) { show_alert(text, false); }
pub fn confirm(text: &str) -> bool { show_alert(text, true) }

pub fn open_url(url: &str) {
    if MainThreadMarker::new().is_none() { return; }
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(url)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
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
    fn bitmap_info_is_premultiplied_first_little_endian() {
        assert_eq!(bitmap_info().0, CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0);
    }
}
