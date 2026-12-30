//! 喵随 MeowFollow · 桌面猫咪指针。行为循环（tick）、菜单模型、设置状态在这里；平台相关的一切走 `platform::Desktop`
//! （docs/架构/平台抽象层.md §2.1、§9 的 main() 骨架）。事件循环在主线程，handler 经 trait 回调平台方法。
#![cfg_attr(windows, windows_subsystem = "windows")]
mod behavior;
mod canvas;
mod cat;
mod coat_packs;
mod face;
mod follow;
mod i18n;
mod overlay;
mod platform;
mod rig;
mod sound;
mod update;
#[cfg(windows)]
mod pointer;

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use std::time::{Duration, Instant};

use overlay::SPR;
use platform::{Desktop, Event, Flow, Frame, Hotkey, MenuId, MenuItem};

const ID_TOGGLE: MenuId = 1;
const ID_POINTER: MenuId = 2;
const ID_PAD: MenuId = 3;
const ID_AUTOSTART: MenuId = 4;
const ID_RESTORE: MenuId = 5;
const ID_QUIT: MenuId = 6;
const ID_SOUND: MenuId = 7;
const ID_UPDATE_CHECK: MenuId = 8;
const ID_UPDATE_AUTO: MenuId = 9;
const ID_SIZE0: MenuId = 10;
const ID_SPEED0: MenuId = 20;
const ID_VOL0: MenuId = 30;
const ID_COAT0: MenuId = 40;
// 品种只在末尾追加，后面的菜单编号随品种数顺延。
const ID_REMOVE_COAT0: MenuId = ID_COAT0 + cat::COATS.len() as MenuId;
const ID_REMOVE_CURRENT0: MenuId = ID_REMOVE_COAT0 + cat::COATS.len() as MenuId;
const ID_LANG0: MenuId = ID_REMOVE_CURRENT0 + cat::COATS.len() as MenuId;
const ID_RELEASES: MenuId = ID_LANG0 + 3;
const ID_UPDATE_NOTIFY: MenuId = ID_RELEASES + 1;
const ID_UPDATE_NOTES: MenuId = ID_RELEASES + 2;
const ID_INSTALL_FIRST: MenuId = ID_UPDATE_NOTES + 1;
static COAT: AtomicI32 = AtomicI32::new(0);
const SIZES: [i32; 5] = [64, 96, 128, 176, 224];
const VOLUMES: [i32; 4] = [20, 40, 70, 100];

static VISIBLE: AtomicBool = AtomicBool::new(true);
static REPLACE: AtomicBool = AtomicBool::new(true);
static SHOW_PAD: AtomicBool = AtomicBool::new(false);
static AUTOSTART: AtomicBool = AtomicBool::new(false);
static SOUND: AtomicBool = AtomicBool::new(true);
static VOLUME: AtomicI32 = AtomicI32::new(40);
static SIZE_PX: AtomicI32 = AtomicI32::new(96);
static SPEED: AtomicI32 = AtomicI32::new(1);
static PREVIEW: AtomicBool = AtomicBool::new(false);
static LANG: AtomicI32 = AtomicI32::new(0);
static EXITING: AtomicBool = AtomicBool::new(false);
/// 启动时从 Desktop::supports_pointer_replace 取一次：mac/Linux 不出「替代指针」「恢复默认指针」两项（§3.8、§9）。
static SUPPORTS_POINTER_REPLACE: AtomicBool = AtomicBool::new(false);

/// 替代现状用 s.hook != 0 / s.shown / s.pointer.active() 三个平台对象内部状态做的判断；trait 不暴露内部状态，main 自己记。
#[derive(Default)]
struct Sync { live: bool, shown: bool, pointer_on: bool, new_beat: bool }

// 第一次查询只建立基线：忽略隐藏期间的低位历史，跨显隐按住的键需松开才能再次触发。
fn volume_pressed(down: &mut Option<bool>, keys: u8) -> bool {
    down.replace(keys != 0) == Some(false) && keys != 0
}

/// 任何改了勾选状态的路径之后都推一次菜单快照（推模型，§3.6）。
fn item(id: MenuId, label: impl Into<String>, checked: bool) -> MenuItem {
    MenuItem::Item { id, label: label.into(), checked, enabled: true }
}

struct UpdateMenu {
    status: update::Status,
    install_id: MenuId,
    notified: std::collections::HashSet<String>,
    updated: bool,
}

impl UpdateMenu {
    fn new() -> Self {
        Self { status: update::Status::Idle, install_id: ID_INSTALL_FIRST, notified: Default::default(), updated: false }
    }

    fn refresh(&mut self, status: update::Status, notify: bool) -> Option<String> {
        // 菜单可能在后台检查时仍然打开。新版本换用新的命令号，旧菜单不能确认新版本。
        // WM_COMMAND 只携带低 16 位。
        let previous = std::mem::replace(&mut self.status, status);
        let update::Status::Available(tag) = &self.status else { return None };
        if previous != self.status {
            self.install_id = if self.install_id == u16::MAX as MenuId { ID_INSTALL_FIRST } else { self.install_id+1 };
        }
        (notify && self.notified.insert(tag.clone())).then(|| tag.clone())
    }

    fn install(&self, id: MenuId) -> Option<update::Check> {
        match &self.status {
            update::Status::Available(tag) if id == self.install_id => Some(update::Check::Install(tag.clone())),
            _ => None,
        }
    }
}

fn coat_menu(packs: &coat_packs::Packs, current: i32) -> MenuItem {
    let mut items = Vec::new();
    let mut remove = Vec::new();
    for (i, k) in cat::COATS.iter().enumerate() {
        let selected = current == i as i32;
        items.push(item(ID_COAT0 + i as MenuId, i18n::coat_label(i, k.name, packs.state(i)), selected));
        if !selected && packs.removable(i) {
            remove.push(item(ID_REMOVE_COAT0 + i as MenuId, i18n::remove_pack(i, k.name, false), false));
        }
    }
    if packs.removable(current as usize) {
        if !remove.is_empty() { remove.push(MenuItem::Separator); }
        let i = current as usize;
        let id = ID_REMOVE_CURRENT0 + i as MenuId;
        let label = i18n::remove_pack(i, cat::COATS[i].name, true);
        // Linux 托盘没有原生确认框，最后一步留在菜单里。
        #[cfg(target_os = "linux")]
        remove.push(MenuItem::Sub { label, items: vec![item(id, i18n::confirm_switch(), false)] });
        #[cfg(not(target_os = "linux"))]
        remove.push(item(id, label, false));
    }
    if !remove.is_empty() {
        items.push(MenuItem::Separator);
        items.push(MenuItem::Sub { label: i18n::remove_packs().into(), items: remove });
    }
    MenuItem::Sub { label: i18n::breeds().into(), items }
}

// 菜单打开期间下载可能完成。只执行和菜单中显示的品种、切换后果都相符的命令。
fn removal_target(cmd: MenuId, current: i32) -> Option<u8> {
    let active = cmd >= ID_REMOVE_CURRENT0;
    let base = if active { ID_REMOVE_CURRENT0 } else { ID_REMOVE_COAT0 };
    let id = cmd.checked_sub(base)?;
    (id > 0 && id < cat::COATS.len() as MenuId && active == (id as i32 == current)).then_some(id as u8)
}

fn menu_model(updates: &UpdateMenu, packs: &coat_packs::Packs) -> Vec<MenuItem> {
    let status = &updates.status;
    let pointer = SUPPORTS_POINTER_REPLACE.load(Relaxed);
    let mut v = vec![item(ID_TOGGLE, i18n::toggle(), VISIBLE.load(Relaxed))];
    if pointer { v.push(item(ID_POINTER, i18n::pointer(), REPLACE.load(Relaxed))); }
    v.push(coat_menu(packs, COAT.load(Relaxed)));
    v.push(item(ID_PAD, i18n::pad(), SHOW_PAD.load(Relaxed)));
    v.push(item(ID_SOUND, i18n::sound(), SOUND.load(Relaxed)));
    let volume = VOLUME.load(Relaxed);
    v.push(MenuItem::Sub { label: i18n::volume().into(), items: VOLUMES.iter().enumerate()
        .map(|(i, &v)| item(ID_VOL0 + i as MenuId, format!("{v}%"), volume == v)).collect() });
    v.push(MenuItem::Separator);
    let size = SIZE_PX.load(Relaxed);
    v.push(MenuItem::Sub { label: i18n::size().into(), items: SIZES.iter().enumerate()
        .map(|(i, &s)| item(ID_SIZE0 + i as MenuId, i18n::size_name(i), s == size)).collect() });
    let speed = SPEED.load(Relaxed);
    v.push(MenuItem::Sub { label: i18n::speed().into(), items: (0..3u32)
        .map(|i| item(ID_SPEED0 + i, i18n::speed_name(i as usize), i as i32 == speed)).collect() });
    let lg = i18n::current();
    v.push(MenuItem::Sub { label: i18n::language().into(), items: vec![
        item(ID_LANG0, i18n::lang_auto(), lg == 0), item(ID_LANG0 + 1, "中文", lg == 1), item(ID_LANG0 + 2, "English", lg == 2)] });
    let notify = update::NOTIFY.load(Relaxed);
    let pin_notes = updates.updated && notify
        && !matches!(status, update::Status::Available(_) | update::Status::Downloading(_));
    match status {
        update::Status::Available(tag) => v.insert(0, item(updates.install_id, i18n::update_new_menu(tag), false)),
        update::Status::Downloading(tag) => v.insert(0, MenuItem::Item {
            id: ID_UPDATE_CHECK, label: i18n::update_progress(tag), checked: false, enabled: false,
        }),
        _ if pin_notes => v.insert(0, item(ID_UPDATE_NOTES, i18n::update_notes(), false)),
        _ => {}
    }
    if !matches!(status, update::Status::Downloading(_)) {
        let label = match status {
            update::Status::Latest => i18n::update_latest(),
            update::Status::Failed => i18n::update_failed(),
            update::Status::Checking => i18n::update_checking(),
            update::Status::Manual => i18n::update_manual(),
            _ => i18n::update_check(),
        };
        v.push(item(ID_UPDATE_CHECK, label, false));
    }
    v.push(item(ID_UPDATE_NOTIFY, i18n::update_notify(), notify));
    v.push(item(ID_UPDATE_AUTO, i18n::update_auto(), update::AUTO.load(Relaxed)));
    if !pin_notes { v.push(item(ID_UPDATE_NOTES, i18n::changelog(), false)); }
    v.push(item(ID_RELEASES, i18n::downloads(), false));
    v.push(MenuItem::Separator);
    v.push(item(ID_AUTOSTART, i18n::autostart(), AUTOSTART.load(Relaxed)));
    if pointer { v.push(item(ID_RESTORE, i18n::restore(), false)); }
    v.push(MenuItem::Separator);
    v.push(item(ID_QUIT, i18n::quit(), false));
    v
}

fn setting(d: &dyn Desktop, key: &str, allowed: &[i32], default: i32) -> i32 {
    let value = d.get_setting(key, default);
    if allowed.contains(&value) { value } else { default }
}

fn load_settings(d: &mut dyn Desktop) {
    SUPPORTS_POINTER_REPLACE.store(d.supports_pointer_replace(), Relaxed);
    SIZE_PX.store(setting(d, "size", &SIZES, 96), Relaxed);
    SPEED.store(d.get_setting("speed", 1).clamp(0, 2), Relaxed);
    SHOW_PAD.store(d.get_setting("mousepad", 0) != 0, Relaxed);
    AUTOSTART.store(d.get_setting("autostart", 0) != 0, Relaxed);
    SOUND.store(d.get_setting("sound", 1) != 0, Relaxed);
    VOLUME.store(setting(d, "volume", &VOLUMES, 40), Relaxed);
    // 默认不替代指针：不盖用户自己的指针方案（小林 2026-12-26 定）；非 Windows 平台一律当 false 读。
    REPLACE.store(d.get_setting("replace", 0) != 0 && SUPPORTS_POINTER_REPLACE.load(Relaxed), Relaxed);
    LANG.store(d.get_setting("lang", 0), Relaxed);
    let auto = d.get_setting("updatecheck", 1) != 0;
    update::AUTO.store(auto, Relaxed);
    // 已明确关闭后台检查的旧配置不因升级而恢复联网。
    update::NOTIFY.store(d.get_setting("updatenotify", auto as i32) != 0, Relaxed);
    COAT.store(cat::coat(d.get_setting("coat", 0)).kind as i32, Relaxed);
}

fn register_hotkeys(d: &mut dyn Desktop) {
    // id 1 = ⌃⌥⇧S 显隐，id 2 = ⌃⌥⇧Q 退出（注册失败与现状一致：忽略）。
    for (id, key) in [(1, 'S'), (2, 'Q')] {
        d.register_hotkey(Hotkey { id, key, ctrl: true, alt: true, shift: true, cmd_or_win: false });
    }
}

/// 托盘猫头也使用同一套实时矢量五官：128×128 直通 RGBA，平台层各自裁切缩放。
fn tray_frame() -> Vec<u8> {
    tray_portrait(cat::coat(COAT.load(Relaxed)))
}

fn tray_portrait(coat: &cat::Coat) -> Vec<u8> {
    let mut c = canvas::Canvas::new(SPR);
    c.clear();
    if coat.kind == cat::MUNCHKIN {
        // 托盘最小只有 16 像素，保留弧形亮边和金色轮廓，省去字样与流苏。
        let fold = |y:f32| [(29.,y),(38.,y+3.5),(48.,y+5.),(58.,y+3.5),(67.,y)];
        c.line(&fold(70.5),13.,0x861731);
        c.line(&fold(70.),11.,0xc21d38);
        c.line(&fold(68.),2.5,0xe74350);
        c.line(&[(54.,74.),(55.,79.)],9.,0xffd575);
        c.line(&[(54.,74.),(55.,79.)],5.,0xae172b);
    }
    face::draw(&mut c, (48.,49.), -1.4, 0., 0., [0.,0.], 0., 0., 0, coat);
    c.finish(coat.ink).to_vec()
}

/// 替代 sync_desktop：返回要弹的警告；EXITING 时不弹。
fn warn(warning: Option<&'static str>) {
    if EXITING.load(Relaxed) { return; }
    if let Some(text) = warning { platform::alert(text); }
}

/// painted = 本帧已 present（现状 painted == Some(s.timer) 的含义：画过才 show）。
fn sync_state(d: &mut dyn Desktop, audio: &mut sound::Audio, s: &mut Sync, painted: bool) -> Option<&'static str> {
    let mut warning = None;
    loop {
        let visible = VISIBLE.load(Relaxed);
        if visible && !s.live {
            PREVIEW.store(false, Relaxed);
            if d.input_start() { s.live = true; s.new_beat = true; } else { // 成功后下一帧 tick 按「新节拍」重置动画状态
                VISIBLE.store(false, Relaxed);
                warning = Some(i18n::warn_hook());
            }
        } else if !visible && s.live {
            // 平台隐藏自己并停输入；停声音、清锁存由这里做（现状 stop() 的顺序）。
            let stopped = d.input_stop();
            audio.stop();
            PREVIEW.store(false, Relaxed);
            d.hide();
            s.live = false; s.shown = false;
            if !stopped { break; } // 无法确认解绑：平台已置退出标志，本轮 handler 返回后结束 run()，不再重装、不弹警告
        } else if visible && !s.shown && painted {
            // 先绘制新位置，再显示窗口和替换指针，避免闪回上一次的画面。
            s.shown = true;
            d.show();
        } else {
            let enabled = visible && s.shown && REPLACE.load(Relaxed);
            if enabled == s.pointer_on { break; }
            if !d.pointer_replace(enabled) {
                REPLACE.store(false, Relaxed);
                warning = Some(i18n::warn_pointer());
            } else { s.pointer_on = enabled; }
        }
    }
    warning
}

fn toggle_visible(d: &mut dyn Desktop, audio: &mut sound::Audio, s: &mut Sync) -> Option<&'static str> {
    if EXITING.load(Relaxed) { return None; }
    VISIBLE.fetch_xor(true, Relaxed);
    sync_state(d, audio, s, false)
}

fn quit(d: &mut dyn Desktop, audio: &mut sound::Audio, s: &mut Sync) {
    EXITING.store(true, Relaxed);
    VISIBLE.store(false, Relaxed);
    sync_state(d, audio, s, false);
}

fn handle_command(d: &mut dyn Desktop, audio: &mut sound::Audio, s: &mut Sync, id: MenuId) {
    match id {
        ID_TOGGLE => { let warning = toggle_visible(d, audio, s); warn(warning); }
        ID_POINTER => {
            REPLACE.fetch_xor(true, Relaxed);
            let warning = sync_state(d, audio, s, false);
            warn(warning);
            d.set_setting("replace", REPLACE.load(Relaxed) as i32);
        }
        ID_SOUND => {
            let on = !SOUND.fetch_xor(true, Relaxed);
            d.set_setting("sound", on as i32);
            PREVIEW.store(on, Relaxed);
        }
        ID_PAD => { let v = !SHOW_PAD.load(Relaxed); SHOW_PAD.store(v, Relaxed); d.set_setting("mousepad", v as i32); }
        ID_UPDATE_NOTES => platform::open_url(update::NOTES_URL),
        ID_RELEASES => platform::open_url(update::RELEASE_URL),
        ID_AUTOSTART => {
            let on = !AUTOSTART.load(Relaxed);
            if d.set_autostart(on) { AUTOSTART.store(on, Relaxed); d.set_setting("autostart", on as i32); } else { platform::alert(i18n::warn_autostart()); }
        }
        ID_RESTORE => {
            if platform::confirm(i18n::restore_question()) {
                REPLACE.store(false, Relaxed);
                d.set_setting("replace", 0);
                let warning = sync_state(d, audio, s, false);
                warn(warning);
                d.restore_default_pointers();
            }
        }
        ID_QUIT => quit(d, audio, s),
        _ if (ID_SIZE0..ID_SIZE0 + SIZES.len() as MenuId).contains(&id) => {
            let size = SIZES[(id - ID_SIZE0) as usize];
            SIZE_PX.store(size, Relaxed);
            d.set_setting("size", size);
        }
        _ if (ID_LANG0..ID_LANG0 + 3).contains(&id) => { let l = (id - ID_LANG0) as i32; i18n::set(l); d.set_setting("lang", l); }
        _ if (ID_VOL0..ID_VOL0 + VOLUMES.len() as MenuId).contains(&id) => {
            let volume = VOLUMES[(id - ID_VOL0) as usize];
            VOLUME.store(volume, Relaxed);
            d.set_setting("volume", volume);
            PREVIEW.store(true, Relaxed);
        }
        _ if id >= ID_SPEED0 && id < ID_SPEED0 + 3 => { SPEED.store((id - ID_SPEED0) as i32, Relaxed); d.set_setting("speed", (id - ID_SPEED0) as i32); }
        _ => {}
    }
}

/// 现有 run() 里 Behavior/Follow/Rig/Canvas 的状态，加三个同步标志。
struct App {
    sync: Sync,
    audio: sound::Audio,
    pad: overlay::Pad,
    dpi: f32,
    size: i32,
    layout: overlay::Layout,
    buf: Vec<u8>,
    cat_state: behavior::Behavior,
    follow: follow::Follow,
    rig: rig::Rig,
    canvas: canvas::Canvas,
    pendant: overlay::Pendant,
    kind: i32,
    last_paint: Option<i64>,
    last_state: u8,
    last_yaw: f32,
    last_pad: Option<usize>,
    was_visible: bool,
    was_audible: bool,
    key_down: Option<bool>,
    wheel_end: i64,
    wheel_dir: i32,
    pad_since: i64,
    pad_id: u8,
    clock: Instant,
    handoff: Option<update::Handoff>,
    update_schedule: update::Schedule,
    updates: UpdateMenu,
    packs: coat_packs::Packs,
}

impl App {
    fn new(d: &dyn Desktop) -> Self {
        let dpi = d.scale_factor();
        let size = (SIZE_PX.load(Relaxed) as f32 * dpi).round() as i32;
        let layout = overlay::Layout::new(size);
        Self {
            sync: Sync::default(), audio: sound::Audio::new(), pad: overlay::Pad::load(), dpi, size, layout,
            buf: vec![0u8; layout.buffer_len()], cat_state: behavior::Behavior::new(), follow: follow::Follow::default(),
            rig: rig::Rig::default(), canvas: canvas::Canvas::new(layout.size), pendant: overlay::Pendant::default(),
            kind: COAT.load(Relaxed), last_paint: None, last_state: u8::MAX, last_yaw: 0., last_pad: None,
            was_visible: false, was_audible: false, key_down: None, wheel_end: 0, wheel_dir: 0, pad_since: 0, pad_id: 100,
            handoff: None, clock: Instant::now(), updates: UpdateMenu::new(), packs: coat_packs::Packs::new(),
            update_schedule: update::Schedule::starting(Instant::now() + Duration::from_secs(8)),
        }
    }

    fn size_px(&self) -> i32 { (SIZE_PX.load(Relaxed) as f32 * self.dpi).round() as i32 }

    fn check_updates(&mut self, request: update::Check) {
        self.update_schedule.record(Instant::now(), &request);
        update::check(request);
    }

    fn refresh_menu(&mut self, d: &mut dyn Desktop) {
        let notify = update::NOTIFY.load(Relaxed);
        let alert = self.updates.refresh(update::status(), notify);
        d.set_menu(menu_model(&self.updates, &self.packs));
        if let Some(tag) = alert { d.notify(i18n::app(), &i18n::update_available(&tag)); }
    }

    fn switch_coat(&mut self, d: &mut dyn Desktop, id: u8) {
        let kind = i32::from(id);
        if d.get_setting("coat", 0) != kind { d.set_setting("coat", kind); }
        if self.kind == kind { return; }
        self.kind = kind;
        COAT.store(kind, Relaxed);
        d.set_tray_icon(&tray_frame(), SPR as u32, SPR as u32);
        self.last_paint = None;
    }

    fn remove_coat(&mut self, d: &mut dyn Desktop, cmd: MenuId) {
        let Some(id) = removal_target(cmd, self.kind) else { return };
        if !self.packs.removable(id as usize) { return; }
        let current = self.kind == i32::from(id);
        #[cfg(not(target_os = "linux"))]
        if current && !platform::confirm(&i18n::remove_question(id as usize)) {
            return;
        }
        let Ok(saved) = d.try_get_setting("coat", 0) else {
            platform::alert(i18n::remove_pack_failed(coat_packs::RemoveError::Settings));
            return;
        };
        let result = self.packs.remove(id, self.kind, saved, |n| {
            d.set_setting("coat", n);
            d.get_setting("coat", -1) == n
        });
        if let Err(error) = result {
            platform::alert(i18n::remove_pack_failed(error));
        } else if current {
            self.switch_coat(d, 0);
        }
    }

    fn run(&mut self, d: &mut dyn Desktop, updated: bool, rollback: bool) {
        self.updates.updated = updated;
        // 启动时先显示默认猫；仅恢复上次选择，断网时保留原设置。
        let saved = d.get_setting("coat", 0);
        if saved != self.kind && (1..cat::COATS.len() as i32).contains(&saved) {
            if let Some(id) = self.packs.select(saved as u8) { self.switch_coat(d, id); }
        }
        self.refresh_menu(d);
        let warning = sync_state(d, &mut self.audio, &mut self.sync, false);
        if updated {
            if warning.is_some() { return; }
            update::acknowledge();
            if update::NOTIFY.load(Relaxed) { d.notify(i18n::app(), i18n::update_installed()); }
        } else {
            warn(warning);
        }
        if rollback {
            d.notify(i18n::app(), i18n::update_reverted());
            self.update_schedule = update::Schedule::starting(Instant::now() + Duration::from_secs(86400));
        }
        d.run(&mut |d: &mut dyn Desktop, ev: Event| self.on_event(d, ev));
    }

    fn on_event(&mut self, d: &mut dyn Desktop, ev: Event) -> Flow {
        match ev {
            Event::Tick => return self.tick(d),
            Event::TrayClick | Event::Hotkey(1) => { let warning = toggle_visible(d, &mut self.audio, &mut self.sync); warn(warning); }
            Event::TrayMenu => d.popup_menu(), // 菜单关闭后选中项以 Menu(id) 回来
            Event::Menu(ID_UPDATE_NOTIFY) => {
                let enabled = !update::NOTIFY.fetch_xor(true, Relaxed);
                d.set_setting("updatenotify", enabled as i32);
                if enabled { self.check_updates(update::Check::Notify); }
                else { d.set_tray_tooltip(i18n::app()); }
            }
            Event::Menu(ID_UPDATE_AUTO) => {
                let enabled = !update::AUTO.fetch_xor(true, Relaxed);
                d.set_setting("updatenotify", update::NOTIFY.load(Relaxed) as i32);
                d.set_setting("updatecheck", enabled as i32);
                if enabled { self.check_updates(update::Check::Automatic); }
            }
            Event::Menu(ID_UPDATE_CHECK) => {
                self.check_updates(if update::AUTO.load(Relaxed) { update::Check::Automatic } else { update::Check::Manual });
            }
            Event::Menu(id) if id >= ID_INSTALL_FIRST => {
                if let Some(request) = self.updates.install(id) { self.check_updates(request); }
            }
            Event::Menu(id) if (ID_COAT0..ID_REMOVE_COAT0).contains(&id) => {
                if let Some(id) = self.packs.select((id - ID_COAT0) as u8) { self.switch_coat(d, id); }
            }
            Event::Menu(id) if (ID_REMOVE_COAT0..ID_LANG0).contains(&id) => {
                self.remove_coat(d, id);
            }
            Event::Coat(id, cached) => {
                if let Some(id) = self.packs.complete(id, cached) { self.switch_coat(d, id); }
            }
            Event::Menu(id) => {
                handle_command(d, &mut self.audio, &mut self.sync, id);
                if id == ID_QUIT { return Flow::Exit; }
            }
            Event::Hotkey(2) => { quit(d, &mut self.audio, &mut self.sync); return Flow::Exit; }
            Event::Hotkey(_) => {} // 只注册了 1/2；其它 id 忽略（现状 match wp { 1 => …, 2 => …, _ => {} }）
            Event::Update => {
                if let Some(next) = update::activate() {
                    self.handoff = Some(next);
                    return Flow::Exit;
                }
                if update::status() == update::Status::Latest && !self.updates.notified.is_empty() {
                    d.set_tray_tooltip(i18n::app());
                }
            }
        }
        if EXITING.load(Relaxed) { return Flow::Exit; }
        self.refresh_menu(d);
        Flow::Continue
    }

    fn tick(&mut self, d: &mut dyn Desktop) -> Flow {
        if self.sync.new_beat {
            // 新节拍（现状 timer != msg.wParam 分支）：重置动画状态与时钟。
            self.sync.new_beat = false;
            self.clock = Instant::now();
            self.cat_state = behavior::Behavior::new();
            self.follow = follow::Follow::default();
            self.rig = rig::Rig::default();
            self.pendant = overlay::Pendant::default();
            self.last_paint = None;
            self.last_state = u8::MAX;
            self.last_yaw = 0.;
            self.last_pad = None;
            self.was_visible = false;
            self.was_audible = false;
            self.key_down = None;
            self.wheel_end = 0;
            self.wheel_dir = 0;
            self.pad_since = 0;
            self.pad_id = 100;
        }
        // 复用可见时的动画节拍，隐藏时不为更新单独唤醒进程。
        if let Some(request) = self.update_schedule.due(Instant::now(), update::AUTO.load(Relaxed), update::NOTIFY.load(Relaxed)) {
            self.check_updates(request);
        }
        let audible = SOUND.load(Relaxed);
        if !audible && self.was_audible { self.audio.stop(); }
        self.was_audible = audible;
        let Some(input) = d.read_input() else { return Flow::Continue };
        let (pt, buttons, pressed, wheel) = (input.cursor, input.buttons, input.pressed, input.wheel);
        let preview = PREVIEW.swap(false, Relaxed);
        // 只查询三个音量键，既不拦截系统调音，也不读取其它键。
        let meow = volume_pressed(&mut self.key_down, d.volume_keys()) || preview;
        let t = self.clock.elapsed().as_millis() as i64;
        let size = self.size_px();
        let screen = d.screen_bounds(pt);
        let (x, y) = self.follow.update(pt, screen, size, SPEED.load(Relaxed), t);
        let (cx, cy) = self.follow.center();
        let dpi = self.dpi;
        let tracking = behavior::Tracking {
            cursor: (pt.0 as f32 / dpi, pt.1 as f32 / dpi),
            center: (cx / dpi, cy / dpi),
            looking: self.follow.looking,
            wake: self.follow.wake,
            circling: self.follow.circling(),
            bound: self.follow.bound_phase(t),
        };
        let pose = self.cat_state.tick(t, tracking, buttons, pressed, wheel, meow, d.busy_cursor());
        self.follow.set_pose(pose.state);
        if let Some(cue) = pose.cue {
            if audible && self.sync.live { self.audio.play(cue, VOLUME.load(Relaxed) as u8); }
        }
        if size != self.size {
            self.size = size;
            self.layout = overlay::Layout::new(size);
            self.buf = vec![0u8; self.layout.buffer_len()];
            self.canvas = canvas::Canvas::new(self.layout.size);
            self.last_paint = None;
        }
        if wheel != 0 { self.wheel_end = t + 350; self.wheel_dir = wheel; }
        let next_pad = overlay::pad_state(buttons, if t < self.wheel_end { self.wheel_dir } else { 0 });
        if next_pad != self.pad_id { self.pad_id = next_pad; self.pad_since = t; }
        let pad_id = self.pad_id;
        let pad_since = self.pad_since;
        let pad_idx = SHOW_PAD.load(Relaxed).then(|| {
            let frames = &self.pad.groups[(pad_id - 100) as usize];
            let n = ((t - pad_since) / if pad_id == 100 { 200 } else { 62 }) as usize;
            frames.start + if (101..=105).contains(&pad_id) { n.min(frames.len() - 1) } else { n % frames.len() }
        });
        let yaw = self.follow.pose_yaw(pose.state);
        let settled = matches!(pose.state, 0 | 8 | 11) && !self.follow.walking
            && (yaw-self.last_yaw).abs() < 0.001 && !self.follow.looking;
        // 睡眠和静坐仅需较低刷新率；新输入、换肤、转身和过渡不等下一拍。
        if settled && pose.state == self.last_state && self.last_pad == pad_idx
            && self.last_paint.is_some_and(|p| t-p < 31) { return Flow::Continue; }
        let mut s = self.rig.sample_action(t, pose.state, pose.phase, yaw, pose.speed, pose.seated_look, pose.roll_dir);
        if matches!(pose.state, 0 | 8) {
            if let Some(phase) = self.follow.delight(t) { s.greet(phase); }
        }
        // 额外离地高度不参与跟随反馈，否则落地时会拉回指针、改变步态。
        let rise = (s.rise * size as f32 / SPR as f32).round() as i32;
        let room = y.saturating_sub(screen.1).max(0);
        let pos = (x - self.layout.margin as i32, y - self.layout.margin as i32 - rise.min(room));
        let frame = cat::draw(&mut self.canvas, &s, pose.state, pose.phase, cat::coat(self.kind));
        let tip = s.tail[8];
        let angle = self.pendant.angle(t, tip.x);
        let layout = self.layout;
        overlay::blit(&mut self.buf, layout, frame, &s, pad_idx.map(|i| (self.pad.data[i], angle)), self.pad.w, self.pad.h);
        let extent = layout.extent as u32;
        if !d.present(Frame { pixels: &self.buf, width: extent, height: extent, stride: extent * 4 }, pos.0, pos.1) { return Flow::Exit; }
        self.last_paint = Some(t);
        self.last_state = pose.state;
        self.last_yaw = yaw;
        self.last_pad = pad_idx;
        if !self.was_visible && self.sync.live {
            let stamp = (VISIBLE.load(Relaxed), REPLACE.load(Relaxed));
            let warning = sync_state(d, &mut self.audio, &mut self.sync, true);
            warn(warning);
            self.was_visible = true;
            // tick 里的 sync 可能把 VISIBLE / REPLACE 翻掉（钩子起不来、指针切换失败）：菜单快照要跟上，否则下次右键还是旧的勾。
            if (VISIBLE.load(Relaxed), REPLACE.load(Relaxed)) != stamp { self.refresh_menu(d); }
        }
        Flow::Continue
    }
}

fn main() {
    let arg = std::env::args().nth(1);
    let updated = matches!(arg.as_deref(), Some("--after-update" | "--after-update-hidden"));
    let rollback = matches!(arg.as_deref(), Some("--update-rollback" | "--update-rollback-hidden"));
    match arg.as_deref() {
        Some("--after-update-hidden" | "--update-rollback-hidden") => VISIBLE.store(false, Relaxed),
        #[cfg(windows)]
        Some("--cursor-guard") => return pointer::guard(),
        #[cfg(not(windows))]
        Some("--cursor-guard") => return, // 只有 Windows 替代指针，守卫进程无事可做
        Some("--help" | "-h") => {
            println!("{}", i18n::cli_help());
            return;
        }
        _ => {}
    }
    let Some(_instance) = platform::single_instance() else { return };
    // 先按系统语言初始化文案：托盘不可用的提示和首次 NIM_ADD 的 tip 都要用它；ini 里的 lang 读到后再覆盖一次。
    i18n::init(0, platform::system_prefers_chinese());
    let mut desktop = match platform::desktop(&tray_frame(), SPR as u32, SPR as u32, i18n::app()) {
        Ok(d) => d,
        Err(platform::InitError::TrayUnavailable) => { if !updated { platform::alert(i18n::warn_tray()); } return; } // 现状
        Err(e) => { eprintln!("{e}"); std::process::exit(1); } // Wayland / 无合成器 / 无 DISPLAY
    };
    load_settings(&mut *desktop);
    if rollback { update::rolled_back(); }
    let tip_before = i18n::app();
    i18n::init(LANG.load(Relaxed), desktop.system_prefers_chinese());
    // 托盘头像和提示已经随 NIM_ADD 加齐，只有 ini 里的花色 / 语言与默认不同时才改一次。
    if COAT.load(Relaxed) != 0 { desktop.set_tray_icon(&tray_frame(), SPR as u32, SPR as u32); }
    if i18n::app() != tip_before { desktop.set_tray_tooltip(i18n::app()); }
    register_hotkeys(&mut *desktop);
    let mut app = App::new(&*desktop);
    app.run(&mut *desktop, updated, rollback);
    update::close();
    let hidden = !VISIBLE.load(Relaxed);
    // handler 返回 Exit（菜单 / 热键）或平台自行结束（WM_CLOSE / WM_ENDSESSION）都在这里收尾：停输入、停声音、还原指针。
    quit(&mut *desktop, &mut app.audio, &mut app.sync);
    if let Some(next) = app.handoff.take() {
        drop(app);
        drop(desktop);
        drop(_instance);
        next.restart(hidden);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn follow_frame(f: &mut follow::Follow, b: &mut behavior::Behavior,
                    t: i64, pt: (i32,i32)) -> behavior::Pose {
        f.update(pt,(0,0,1920,1080),96,1,t);
        let input = behavior::Tracking {
            cursor:(pt.0 as f32,pt.1 as f32), center:f.center(), wake:f.wake,
            looking:f.looking, circling:f.circling(), bound:f.bound_phase(t),
        };
        let pose = b.tick(t,input,0,0,0,false,false);
        f.set_pose(pose.state);
        pose
    }

    #[test]
    fn seated_orbit_keeps_the_anchor_and_restarts_only_the_sleep_timer() {
        let (mut f,mut b) = (follow::Follow::default(),behavior::Behavior::new());
        for t in [0,2000,2300] { follow_frame(&mut f,&mut b,t,(400,400)); }
        let (x,y) = f.center();
        let mut pt = (0,0);
        let mut greeted = false;
        for i in 0..=144 {
            let a = std::f32::consts::TAU*i as f32/72.;
            pt = ((x-80.*a.cos()).round() as i32,(y-80.*a.sin()).round() as i32);
            let t = 2400+i*20;
            let p = follow_frame(&mut f,&mut b,t,pt);
            assert!(p.state==0 && p.seated_look && p.speed==0.);
            assert_eq!(f.center(),(x,y));
            greeted |= f.delight(t).is_some();
        }
        assert!(greeted);
        assert_eq!(follow_frame(&mut f,&mut b,7500,pt).state,0);
        assert_eq!(follow_frame(&mut f,&mut b,20300,pt).state,10);
        assert_eq!(follow_frame(&mut f,&mut b,21100,pt).state,11);
        let facing = f.yaw();
        for t in (21110..21300).step_by(10) {
            let p = follow_frame(&mut f,&mut b,t,(1540,850));
            assert_eq!(p.state,12);
            assert_eq!((f.center(),f.yaw()),((x,y),facing));
        }
        follow_frame(&mut f,&mut b,21300,(1540,850));
        let p = follow_frame(&mut f,&mut b,21310,(1540,850));
        assert!(matches!(p.state,1|9) && f.center().0>x);
    }

    #[test]
    fn fall_ignores_flicks_and_turns_until_the_animation_finishes() {
        let (mut f,mut b) = (follow::Follow::default(),behavior::Behavior::new());
        let mut state = 8;
        for i in 0..=4 {
            state = follow_frame(&mut f,&mut b,i*60,(500+90*(i%2) as i32,400)).state;
        }
        assert_eq!(state,14);
        let anchor = (f.center(),f.yaw());
        for i in 1..150 {
            let pt = if i%2==0 {(100,100)} else {(1750,850)};
            let t = 240+16*i;
            assert_eq!(follow_frame(&mut f,&mut b,t,pt).state,14);
            assert_eq!((f.center(),f.yaw()),anchor);
            assert!(!f.walking && f.bound_phase(t).is_none());
        }
        follow_frame(&mut f,&mut b,2640,(1750,850));
        let p = follow_frame(&mut f,&mut b,2656,(1750,850));
        assert!(matches!(p.state,1|9) && f.center().0>anchor.0.0);
    }

    #[test]
    fn all_vector_coats_work_at_fractional_times_and_angles() {
        let mut c = canvas::Canvas::new(96);
        let mut hashes = std::collections::HashSet::new();
        assert_eq!(cat::coat(-1).kind, 0);
        assert_eq!(cat::coat(99).kind, 0);
        for (idx, entry) in cat::COATS.iter().enumerate() {
            let k = cat::fixture(idx);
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
            assert!(hashes.insert(pixels), "duplicate coat: {}", entry.name);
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
    fn orbit_and_dash_do_not_hijack_clicks_or_trigger_shakes() {
        let mut b = behavior::Behavior::new();
        let mut f = follow::Follow::default();
        let bounds = (0,0,3840,1080);
        f.update((420,400),bounds,96,1,0);
        let (x,y) = f.center();
        for i in 1..=91 {
            let a = std::f32::consts::TAU*i as f32 / 28.;
            let t = i*16;
            let point = if i<90 { ((x-43.*a.cos()) as i32,(y-43.*a.sin()) as i32) } else { (2300,400) };
            f.update(point,bounds,96,1,t);
            let tracking = behavior::Tracking { cursor: (point.0 as f32,point.1 as f32), center: f.center(),
                looking: f.looking, wake: f.wake, circling: f.circling(), bound: f.bound_phase(t) };
            let down = u32::from(i==91);
            let pose = b.tick(t,tracking,down,down,0,false,false);
            assert_eq!(pose.state, if i<90 {8} else if i==90 {20} else {2});
        }
    }

    #[test]
    fn resume_ignores_hidden_volume_history_and_held_keys() {
        // keys：位 1 加 / 2 减 / 4 静音（当前按住或自上次查询以来按过）。
        let mut down = None;
        assert!(!volume_pressed(&mut down, 1));
        assert!(!volume_pressed(&mut down, 1));
        assert!(!volume_pressed(&mut down, 0));
        assert!(volume_pressed(&mut down, 1));
        down = None;
        assert!(!volume_pressed(&mut down, 0b111));
        assert!(!volume_pressed(&mut down, 0b111));
        assert!(!volume_pressed(&mut down, 0));
        assert!(volume_pressed(&mut down, 0b100));
    }

    #[test]
    fn cow_cat_portrait_keeps_a_white_muzzle_below_the_dark_mask() {
        let portrait = tray_portrait(cat::fixture(cat::COW_CAT as usize));
        for n in [16, 24, 32] {
            let icon = platform::icon::crop(&portrait, SPR, n);
            let pixel = |x, y| icon[(y*n/16)*n+x*n/16];
            for [r,g,b,a] in [pixel(7,4),pixel(3,7),pixel(12,7)] {
                assert!(a > 240. && r.max(g).max(b) < 100., "{n} {r} {g} {b}");
            }
            let [r,g,b,a] = pixel(7,12);
            assert!(a > 240. && r.min(g).min(b) > 210., "{n} {r} {g} {b}");
        }
    }

    #[test]
    fn tiny_munchkin_portrait_keeps_the_red_scarf_and_gold_trim() {
        let portrait = tray_portrait(cat::fixture(cat::MUNCHKIN as usize));
        for size in [16, 24, 32] {
            let crop = platform::icon::crop(&portrait, SPR, size);
            let neck = &crop[size * (size * 3 / 4)..];
            assert!(neck.iter().any(|&[r,g,b,a]| a > 200. && r > 160. && g < 90. && b < 110.));
            assert!(neck.iter().any(|&[r,g,b,a]| a > 200. && r > 220. && g > 140. && b < 150.));
        }
    }

    #[test]
    fn removal_commands_are_bound_to_the_coat_and_its_active_status() {
        assert_eq!(removal_target(ID_REMOVE_COAT0 + 11, 12), Some(11));
        assert_eq!(removal_target(ID_REMOVE_COAT0 + 11, 11), None);
        assert_eq!(removal_target(ID_REMOVE_CURRENT0 + 12, 12), Some(12));
        assert_eq!(removal_target(ID_REMOVE_CURRENT0 + 12, 11), None);
        for id in [ID_REMOVE_COAT0, ID_REMOVE_CURRENT0, ID_LANG0, ID_INSTALL_FIRST] {
            assert_eq!(removal_target(id, 0), None);
        }
    }

    #[test]
    fn remove_submenu_contains_only_cached_packs_and_disappears_when_empty() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("meow-coat-menu-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("12.txt"), cat::PACKS[12]).unwrap();
        fs::write(dir.join("11.txt"), cat::PACKS[11]).unwrap();
        let mut packs = coat_packs::Packs::in_dir(Some(dir.clone()));
        let MenuItem::Sub { items, .. } = coat_menu(&packs, 11) else { panic!() };
        assert!(matches!(&items[11], MenuItem::Item { id, checked: true, .. } if *id == ID_COAT0 + 11));
        assert!(matches!(items[cat::COATS.len()], MenuItem::Separator));
        let Some(MenuItem::Sub { items: remove, .. }) = items.last() else { panic!() };
        let [MenuItem::Item { id, .. }, MenuItem::Separator, active] = remove.as_slice() else { panic!() };
        assert_eq!(*id, ID_REMOVE_COAT0 + 12);
        #[cfg(target_os = "linux")]
        let active = match active {
            MenuItem::Sub { items, .. } if items.len() == 1 => &items[0],
            _ => panic!(),
        };
        assert!(matches!(active, MenuItem::Item { id, checked: false, enabled: true, .. }
            if *id == ID_REMOVE_CURRENT0 + 11 && *id < ID_LANG0));
        packs.remove(12, 11, 11, |_| panic!()).unwrap();
        packs.remove(11, 11, 11, |n| n == 0).unwrap();
        let MenuItem::Sub { items, .. } = coat_menu(&packs, 0) else { panic!() };
        assert_eq!(items.len(), cat::COATS.len());
        assert!(matches!(&items[0], MenuItem::Item { checked: true, .. }));
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn menu_model_hides_windows_only_items_off_windows() {
        let packs = coat_packs::Packs::new();
        fn ids(items: &[MenuItem]) -> Vec<MenuId> {
            let mut out = Vec::new();
            for it in items {
                match it {
                    MenuItem::Item { id, .. } => out.push(*id),
                    MenuItem::Sub { items, .. } => out.extend(ids(items)),
                    MenuItem::Separator => {}
                }
            }
            out
        }
        SUPPORTS_POINTER_REPLACE.store(false, Relaxed);
        let all = ids(&menu_model(&UpdateMenu::new(), &packs));
        assert!(!all.contains(&ID_POINTER) && !all.contains(&ID_RESTORE));
        assert!(all.contains(&ID_TOGGLE) && all.contains(&ID_UPDATE_CHECK) && all.contains(&ID_QUIT));
        assert_eq!(all.iter().filter(|&&id| id == ID_UPDATE_NOTES).count(), 1);
        assert!(all.contains(&ID_UPDATE_AUTO) && all.contains(&ID_UPDATE_NOTIFY) && all.contains(&ID_RELEASES));
        SUPPORTS_POINTER_REPLACE.store(true, Relaxed);
        let all = ids(&menu_model(&UpdateMenu::new(), &packs));
        assert!(all.contains(&ID_POINTER) && all.contains(&ID_RESTORE));
        // 顺序与原 show_menu 一致：显隐、替代、品种、挂件、音效、音量、分隔、大小、速度、语言、更新、自启、恢复、分隔、退出。
        assert_eq!(all[..3], [ID_TOGGLE, ID_POINTER, ID_COAT0]);
        assert_eq!(all.iter().collect::<std::collections::HashSet<_>>().len(), all.len());
        for i in 0..cat::COATS.len() { assert!(all.contains(&(ID_COAT0 + i as MenuId))); }
        assert_eq!(all[all.len() - 3..], [ID_AUTOSTART, ID_RESTORE, ID_QUIT]);
        let mut updates = UpdateMenu::new();
        updates.updated = true;
        let after_install = ids(&menu_model(&updates, &packs));
        assert_eq!(after_install[0], ID_UPDATE_NOTES);
        assert_eq!(after_install.iter().filter(|&&id| id == ID_UPDATE_NOTES).count(), 1);
        updates.refresh(update::Status::Available("v999.1.0".into()), false);
        let menu = menu_model(&updates, &packs);
        assert!(matches!(&menu[0], MenuItem::Item { id, label, enabled: true, .. } if *id == updates.install_id && label.contains("v999.1.0")));
        assert!(ids(&menu).contains(&ID_UPDATE_CHECK));
        assert!(ids(&menu).contains(&ID_UPDATE_NOTES));
        assert!(!all.contains(&updates.install_id));
    }

    #[test]
    fn stale_menu_cannot_confirm_a_new_release_and_repeat_polls_are_quiet() {
        let mut menu = UpdateMenu::new();
        let offer = update::Status::Available("v999.1.0".into());
        assert_eq!(menu.refresh(offer.clone(), false), None);
        assert_eq!(menu.refresh(offer.clone(), true).as_deref(), Some("v999.1.0"));
        let id = menu.install_id;
        assert_eq!(menu.install(id), Some(update::Check::Install("v999.1.0".into())));
        menu.refresh(update::Status::Checking, true);
        assert_eq!(menu.install(id), None);
        assert_eq!(menu.refresh(offer, true), None);
        assert_eq!(menu.refresh(update::Status::Available("v999.2.0".into()), true).as_deref(), Some("v999.2.0"));
        assert_eq!(menu.install(id), None);
        assert_eq!(menu.install(menu.install_id), Some(update::Check::Install("v999.2.0".into())));
        assert_eq!(menu.refresh(update::Status::Available("v999.1.0".into()), true), None);
    }
}
