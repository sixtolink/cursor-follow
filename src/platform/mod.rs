//! 平台抽象层（docs/架构/平台抽象层.md §3）：主线程独占的 `Desktop`、音频线程用的 `PcmSink`、
//! 事件与类型、工厂函数。Windows 代码在 win.rs，macOS 在 mac.rs，Linux(X11) 在 linux.rs；
//! `ini.rs`（mac/Linux 的 ini 读写）与 `icon.rs`（托盘头像裁切缩放）三平台共用。

pub type MenuId = u32;
pub type HotkeyId = u32;

/// 预乘 BGRA8，自顶向下，每像素 4 字节，stride 为每行字节数。与 `overlay::blit` 的输出一致。
#[derive(Clone, Copy)]
pub struct Frame<'a> {
    pub pixels: &'a [u8],
    pub width: u32,
    pub height: u32,
    pub stride: u32,
}

/// 坐标：物理像素，主屏左上角为原点，y 向下，副屏可为负（Windows 虚拟桌面坐标）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Input {
    pub cursor: (i32, i32), // 指针热点
    pub buttons: u32,       // 当前按住的键：1 左、2 右、4 中（位序与 Windows / NSEvent.pressedMouseButtons / X11 Button1/3/2 一致）
    pub pressed: u32,       // 自上次读取以来新按下的键位（边沿锁存，读后清零）
    pub wheel: i32,         // 自上次读取以来的滚轮累计：+ 向上/远离用户，- 向下/朝向用户；横滚 + 右 - 左；符号有意义，幅值无意义
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuItem {
    Separator,
    Item { id: MenuId, label: String, checked: bool, enabled: bool },
    Sub { label: String, items: Vec<MenuItem> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub id: HotkeyId,
    pub key: char, // 'A'..='Z'
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub cmd_or_win: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // TrayMenu 只在 Windows/mac 构造（Linux 的宿主自己弹菜单）
pub enum Event {
    Tick,
    TrayClick,
    TrayMenu,
    Menu(MenuId),
    Hotkey(HotkeyId),
    /// 后台线程（更新检查）有结果；经 `post()` 投递，平台层在事件循环里排空后派发。
    Update,
    /// 品种分包已处理。None 为失败，Some(false) 仅本次可用，Some(true) 已缓存。
    Coat(u8, Option<bool>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow { Continue, Exit }

#[derive(Debug)]
#[allow(dead_code)] // TrayUnavailable 只在 Windows/mac 构造（Linux 无托盘宿主是降级而不是失败）
pub enum InitError {
    TrayUnavailable,
    Unsupported(&'static str),
    Other(String),
}

impl std::fmt::Display for InitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InitError::TrayUnavailable => write!(f, "tray unavailable"),
            InitError::Unsupported(text) => write!(f, "{text}"),
            InitError::Other(text) => write!(f, "{text}"),
        }
    }
}

pub trait PcmSink {
    /// 单声道 16 位 PCM，rate 固定 22050。异步播放，true 表示已排队。volume 已由 synth 烘进样本。
    fn play(&mut self, pcm: &[i16], rate: u32) -> bool;
    /// 同步停止；false 表示无法确认已停（Windows 现状：驱动拒绝时保留内存并返回 false）。
    fn stop(&mut self) -> bool;
}

pub trait Desktop {
    // ── 生命周期与事件循环 ─────────────────────────────────────────────
    /// 阻塞直到 handler 返回 Flow::Exit，或平台自己决定退出（Windows：WM_ENDSESSION、无法确认解绑钩子）。
    /// 只在 input_start() 成功后、input_stop() 之前派发 Event::Tick。handler 执行期间不再派发任何事件。
    fn run(&mut self, handler: &mut dyn FnMut(&mut dyn Desktop, Event) -> Flow);

    // ── 覆盖层 ──────────────────────────────────────────────────────
    /// 把帧贴到屏幕坐标 (x, y)（帧左上角，物理像素）。窗口隐藏时也可调用（先画后显）。
    /// 帧尺寸变化时平台自行重建缓冲。false = 系统拒绝，调用方退出（现状：UpdateLayeredWindow 失败 → break → quit）。
    fn present(&mut self, frame: Frame<'_>, x: i32, y: i32) -> bool;
    /// 显示，不激活本进程、不抢焦点（现状 SW_SHOWNOACTIVATE）。
    fn show(&mut self);
    /// 隐藏（现状 SW_HIDE）。
    fn hide(&mut self);

    // ── 输入 ────────────────────────────────────────────────────────
    /// 开始产生 Tick 与输入事件。false = 起不来（现状：钩子或计时器失败 → 隐藏 + warn_hook）。
    fn input_start(&mut self) -> bool;
    /// 停止 Tick 与输入，清空边沿/滚轮锁存。返回 false = 无法确认已解绑：平台已隐藏窗口并将在本轮 handler
    /// 返回后结束 run()，调用方不得再次 input_start（Windows 现状：UnhookWindowsHookEx 失败 → PostQuitMessage）。
    /// 停声音由调用方做（现状 stop() 里的 audio.stop()）。
    fn input_stop(&mut self) -> bool;
    /// 本帧输入。None = 指针位置读取失败，调用方跳过本帧（现状 GetCursorPos 失败 → continue）。
    fn read_input(&mut self) -> Option<Input>;
    /// 音量键当前按下的位：1 加 / 2 减 / 4 静音。只查这三个键，不拦系统调音。
    fn volume_keys(&self) -> u8;
    /// 系统忙碌指针是否正在显示。做不到的平台恒 false。
    fn busy_cursor(&self) -> bool;
    /// 逻辑像素 → 物理像素的比例，进程启动时取一次，运行中不变（Windows 现状：GetDpiForSystem/96）。
    fn scale_factor(&self) -> f32;
    /// 点所在显示器的矩形 (left, top, right, bottom)，物理像素。找不到时回退主屏整屏（现状 MonitorFromPoint + GetMonitorInfoW）。
    fn screen_bounds(&self, point: (i32, i32)) -> (i32, i32, i32, i32);
    /// 注册全局热键。重复按下不重复触发（现状 MOD_NOREPEAT）。false = 已被占用。
    fn register_hotkey(&mut self, hotkey: Hotkey) -> bool;

    // ── 托盘与菜单 ───────────────────────────────────────────────────
    /// 托盘头像：128×128 直通 RGBA（canvas::finish 的输出）。平台各自经 icon.rs 裁头脸框 (11,12,74,74) 再缩放。
    fn set_tray_icon(&mut self, rgba: &[u8], width: u32, height: u32);
    fn set_tray_tooltip(&mut self, text: &str);
    /// 推菜单快照。勾选状态变了就推；Linux 会立即刷新 D-Bus 菜单，Windows/mac 只存不弹。
    fn set_menu(&mut self, items: Vec<MenuItem>);
    /// 弹出快照菜单（响应 Event::TrayMenu）。Windows/mac 阻塞到菜单关闭；选中项之后以 Event::Menu 派发。
    /// Linux 不会收到 TrayMenu，此函数为空操作。
    fn popup_menu(&mut self);
    /// 托盘气泡 / 系统通知（更新提示）。做不到通知的平台改托盘提示文字，由平台层决定。
    fn notify(&mut self, title: &str, body: &str);

    // ── 系统集成 ────────────────────────────────────────────────────
    /// 开机自启开关。false = 平台做不到（mac：不在 .app 包里；Linux：autostart 目录不可写）。
    /// ini 里的 autostart 键由调用方按返回值写。
    fn set_autostart(&mut self, on: bool) -> bool;
    /// 设置读写，整数，节名 cat（size/speed/mousepad/autostart/sound/volume/replace/coat/lang/updatecheck/updatenotify）。
    /// 删除等操作必须区分设置缺失和读失败。普通偏好读取失败时沿用默认值。
    fn try_get_setting(&self, key: &str, default: i32) -> std::io::Result<i32>;
    fn get_setting(&self, key: &str, default: i32) -> i32 {
        self.try_get_setting(key, default).unwrap_or(default)
    }
    fn set_setting(&mut self, key: &str, value: i32);
    /// 系统显示语言是否中文（i18n「跟随系统」）。Windows：GetUserDefaultUILanguage；mac：NSLocale.preferredLanguages；Linux：LC_ALL / LANG。
    /// 与自由函数 system_prefers_chinese() 相同：托盘不可用时（desktop() 失败）提示文案也要按系统语言，所以不依赖 Desktop。
    fn system_prefers_chinese(&self) -> bool { system_prefers_chinese() }

    // ── 指针替代（Windows 独有）────────────────────────────────────────
    fn supports_pointer_replace(&self) -> bool; // Windows true；mac/Linux false
    fn pointer_replace(&mut self, on: bool) -> bool;
    fn restore_default_pointers(&mut self);
}

#[cfg(windows)]
mod win;
#[cfg(windows)]
use win as imp;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
use mac as imp;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as imp;

// 卡 A 的 mac/Linux 占位还没用到裁切缩放和 ini（卡 B/C 接上），先压掉 never-used 警告。
#[allow(dead_code)]
pub mod icon;
#[cfg(not(windows))]
#[allow(dead_code)]
pub mod ini;
#[cfg(not(windows))]
mod http_unix;
#[cfg(not(windows))]
mod unix_audio;

// InstanceGuard 只作为 single_instance() 的返回类型出现，名字不被引用：压掉 unused-import 警告。
#[allow(unused_imports)]
pub use imp::{alert, confirm, open_url, pcm_sink, single_instance, system_prefers_chinese, InstanceGuard};

/// 与设置文件同目录，按缓存格式版本分开。这里只计算路径，下载时再创建目录。
pub fn coat_cache_dir() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    let dir = std::env::current_exe().ok()?.parent()?.to_owned();
    #[cfg(not(windows))]
    let dir = imp::settings_dir();
    Some(dir.join("MeowFollow-coats").join("v1"))
}

/// 建桌面：Windows = DPI 感知、两个窗口、托盘 NIM_ADD（带头像与提示，一次加齐）；托盘失败 → Err(TrayUnavailable)。
/// `icon` 是 128×128 直通 RGBA（canvas::finish 的输出），平台各自裁切缩放；`tip` 是托盘提示文字。
/// main 先用 system_prefers_chinese() 初始化 i18n 再调这里，这样 warn_tray 的文案语言正确、NIM_ADD 只做一次。
pub fn desktop(icon: &[u8], icon_width: u32, icon_height: u32, tip: &str) -> Result<Box<dyn Desktop>, InitError> {
    imp::desktop(icon, icon_width, icon_height, tip)
}

/// 跨线程事件邮箱：后台线程（更新检查、热键库、托盘服务）把事件放进来，平台层在自己的事件循环里排空。
use std::sync::Mutex;

static INBOX: Mutex<std::collections::VecDeque<Event>> = Mutex::new(std::collections::VecDeque::new());

/// 任何线程可调。事件在主线程的 handler 之外被派发（Windows 经窗口消息唤醒，mac 经常驻定时器，Linux 每轮排空）。
pub fn post(event: Event) {
    if let Ok(mut inbox) = INBOX.lock() { inbox.push_back(event); }
    imp::wake();
}

/// 平台层专用：取出并清空邮箱。
pub(crate) fn take_events() -> Vec<Event> {
    match INBOX.lock() {
        Ok(mut inbox) => inbox.drain(..).collect(),
        Err(poisoned) => poisoned.into_inner().drain(..).collect(),
    }
}

/// 仅 GitHub 附件需要跳转到存储服务。官网和杭州镜像必须直接返回文件。
pub(crate) fn allow_redirects(url: &str) -> bool {
    url.starts_with("https://github.com/")
}

/// 有大小上限的 HTTPS GET；清单和安装包使用不同的限额。
pub fn http_get(url: &str, limit: usize) -> Option<Vec<u8>> {
    if !url.starts_with("https://") { return None; }
    #[cfg(windows)]
    { imp::http_get(url, limit) }
    #[cfg(not(windows))]
    { http_unix::get(url, limit) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inbox_keeps_order_and_drains() {
        post(Event::Tick);
        post(Event::Update);
        let taken = take_events();
        assert_eq!(taken, vec![Event::Tick, Event::Update]);
        assert!(take_events().is_empty());
    }
}
