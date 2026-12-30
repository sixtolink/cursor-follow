//! 界面语言：默认跟随系统显示语言（由平台层判定，main 把 Desktop::system_prefers_chinese 的结果传进来），托盘可手动切换；
//! 选择存在 ini 的 lang 键（0 跟随系统 / 1 中文 / 2 English）。
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};

static LANG: AtomicI32 = AtomicI32::new(0);
static SYSTEM_ZH: AtomicBool = AtomicBool::new(false);
static RESOLVED: AtomicI32 = AtomicI32::new(1);

fn resolve() {
    let saved = LANG.load(Relaxed);
    let zh = if saved == 1 { true } else if saved == 2 { false } else { SYSTEM_ZH.load(Relaxed) };
    RESOLVED.store(if zh { 1 } else { 2 }, Relaxed);
}
/// `system_zh`：系统显示语言是否中文（Windows GetUserDefaultUILanguage、mac preferredLanguages、Linux LC_ALL/LANG）。
pub fn init(saved: i32, system_zh: bool) { SYSTEM_ZH.store(system_zh, Relaxed); LANG.store(saved.clamp(0, 2), Relaxed); resolve(); }
pub fn set(saved: i32) { LANG.store(saved.clamp(0, 2), Relaxed); resolve(); }
pub fn current() -> i32 { LANG.load(Relaxed) }

fn pick(zh: &'static str, en: &'static str) -> &'static str { if RESOLVED.load(Relaxed) == 1 { zh } else { en } }
fn pick_slice(zh: &[&'static str], en: &[&'static str], i: usize) -> &'static str {
    let s = if RESOLVED.load(Relaxed) == 1 { zh } else { en }; s.get(i).copied().unwrap_or("-")
}

pub fn app() -> &'static str { pick("喵随", "MeowFollow") }
pub fn toggle() -> &'static str { pick("显示小猫（Ctrl+Alt+Shift+S）", "Show cat (Ctrl+Alt+Shift+S)") }
pub fn pointer() -> &'static str { pick("用小猫替代普通指针", "Replace pointer with the cat") }
pub fn breeds() -> &'static str { pick("猫咪品种", "Coat") }
const COAT_EN: [&str; crate::cat::COATS.len()] = [
    "Orange tabby", "Black", "British Shorthair", "Siamese", "Calico",
    "Silver shaded", "Ragdoll", "Chinese Li Hua", "Maine Coon",
    "Golden shaded", "Devon Rex", "Abyssinian", "Munchkin", "Cow cat",
];
pub fn coat(i: usize, zh: &'static str) -> &'static str { if RESOLVED.load(Relaxed) == 1 { zh } else { COAT_EN.get(i).copied().unwrap_or("Cat") } }
pub fn coat_label(i: usize, zh: &'static str, state: crate::coat_packs::State) -> String {
    use crate::coat_packs::State::*;
    let name = coat(i, zh);
    let status = match state {
        Ready => return name.into(),
        Remote => pick("下载", "Download"),
        Loading => pick("加载中…", "Loading…"),
        Failed => pick("重试", "Retry"),
        Temporary => pick("仅本次", "This session only"),
    };
    format!("{name} · {status}")
}
pub fn remove_packs() -> &'static str { pick("删除品种包", "Remove coat packs") }
pub fn remove_pack(i: usize, zh: &'static str, current: bool) -> String {
    let name = coat(i, zh);
    if current {
        format!("{} · {name}…", pick("删除当前品种", "Remove current coat"))
    } else {
        format!("{} {name}", pick("删除", "Remove"))
    }
}
#[cfg(target_os = "linux")]
pub fn confirm_switch() -> &'static str {
    pick("确认删除并切回橘白虎斑", "Remove and switch to Orange tabby")
}
#[cfg(not(target_os = "linux"))]
pub fn remove_question(i: usize) -> String {
    let name = coat(i, crate::cat::COATS[i].name);
    if RESOLVED.load(Relaxed) == 1 {
        format!("删除「{name}」的品种包并切回橘白虎斑？\n\n下次选择「{name}」时需要联网重新下载。")
    } else {
        format!("Remove {name} and switch to Orange tabby?\n\nYou’ll need an internet connection to download {name} again.")
    }
}
pub fn remove_pack_failed(error: crate::coat_packs::RemoveError) -> &'static str {
    use crate::coat_packs::RemoveError::*;
    match error {
        InvalidPack => pick("缓存文件未通过校验，已保留原文件。", "The cached file failed verification and was left untouched."),
        File => pick("无法删除品种包，请检查缓存文件和目录权限。", "Could not remove the coat pack. Check the cached file and folder permissions."),
        Settings => pick("无法读取或保存品种设置，已保留品种包。请检查设置文件是否被占用或只读。", "The coat pack was kept because the settings could not be read or saved. Check whether the settings file is locked or read-only."),
        Restore => pick("删除失败，也无法恢复原设置。请重新选择要在启动时使用的猫。", "Removal failed and the previous setting could not be restored. Select the coat to use at startup again."),
    }
}
pub fn pad() -> &'static str { pick("尾巴上的鼠标挂件", "Mouse charm") }
pub fn sound() -> &'static str { pick("互动音效", "Sounds") }
pub fn volume() -> &'static str { pick("音效音量", "Volume") }
pub fn size() -> &'static str { pick("大小", "Size") }
pub fn size_name(i: usize) -> &'static str { pick_slice(&["迷你", "小", "中", "大", "特大"], &["Tiny", "Small", "Medium", "Large", "Huge"], i) }
pub fn speed() -> &'static str { pick("跟随速度", "Follow speed") }
pub fn speed_name(i: usize) -> &'static str { pick_slice(&["慢", "中", "快"], &["Slow", "Normal", "Fast"], i) }
pub fn language() -> &'static str { pick("语言", "Language") }
pub fn lang_auto() -> &'static str { pick("跟随系统", "Follow system") }
pub fn autostart() -> &'static str { pick("开机自启", "Start at login") }
/// 平台做不到开机自启时（mac：不在 .app 包里运行；Linux：autostart 目录不可写）。
pub fn warn_autostart() -> &'static str { pick("无法设置开机自启：请检查自启动设置是否可写（macOS 要从「应用程序」里的 MeowFollow.app 运行）。", "Could not enable start at login: check that the autostart settings are writable (on macOS, run MeowFollow.app from your Applications folder).") }
pub fn restore() -> &'static str { pick("恢复 Windows 默认指针", "Restore Windows default pointers") }
pub fn quit() -> &'static str { pick("退出（Ctrl+Alt+Shift+Q）", "Quit (Ctrl+Alt+Shift+Q)") }
pub fn warn_hook() -> &'static str { pick("无法启动鼠标事件或动画计时器，已隐藏小猫。可从托盘重新显示。", "Could not start the mouse hook or animation timer; the cat is hidden. Show it again from the tray.") }
pub fn warn_pointer() -> &'static str { pick("无法切换猫咪指针，已停用替代模式。可在 Windows 鼠标设置中重新应用原指针方案。", "Could not switch to the cat pointer; replacement mode is off. Re-apply your original pointer scheme in Windows mouse settings.") }
pub fn warn_tray() -> &'static str { pick("托盘不可用，未替代指针。", "Tray unavailable; pointer not replaced.") }
pub fn restore_question() -> &'static str { pick("把系统指针恢复为 Windows 默认？\n\n当前的指针方案会被替换（文件不会删除，可以重新装回）。", "Restore Windows default pointers?\n\nYour current pointer scheme will be replaced (files are kept, you can reinstall it).") }
pub fn cli_help() -> &'static str { pick("喵随 MeowFollow · 右键托盘选猫和设置音效，Ctrl+Alt+Shift+S 显隐，Ctrl+Alt+Shift+Q 退出", "MeowFollow · right-click the tray icon for cats and settings, Ctrl+Alt+Shift+S show/hide, Ctrl+Alt+Shift+Q quit") }

pub fn update_check() -> &'static str { pick("检查更新", "Check for updates") }
pub fn update_auto() -> &'static str { pick("自动更新（下载并重启）", "Auto-update and restart") }
pub fn update_notify() -> &'static str { pick("更新推送", "Update notifications") }
pub fn update_available(v: &str) -> String { format!("{} {v}", pick("发现新版本", "Update available")) }
pub fn update_installed() -> &'static str { pick(concat!("已更新至 v", env!("CARGO_PKG_VERSION")), concat!("Updated to v", env!("CARGO_PKG_VERSION"))) }
pub fn changelog() -> &'static str { pick("更新日志", "Release notes") }
pub fn update_notes() -> String { format!("{} · {}", update_installed(), changelog()) }
pub fn update_latest() -> &'static str { pick("已是最新版本", "Up to date") }
pub fn update_failed() -> &'static str { pick("更新失败，点此重试", "Update failed — retry") }
pub fn update_checking() -> &'static str { pick("正在检查更新…", "Checking for updates…") }
pub fn update_manual() -> &'static str { pick("无法安装，点此重试", "Cannot install — retry") }
pub fn update_reverted() -> &'static str { pick("新版未能启动，已恢复原版本。", "The update could not start. The previous version was restored.") }
pub fn update_new_menu(v: &str) -> String { format!("{} · {}", update_available(v), pick("安装并重启", "Install and restart")) }
pub fn update_progress(v: &str) -> String { if RESOLVED.load(Relaxed) == 1 { format!("正在下载并验证 {v}…") } else { format!("Downloading and verifying {v}…") } }
pub fn downloads() -> &'static str { pick(concat!("官网下载页 · 当前 v", env!("CARGO_PKG_VERSION")), concat!("Official downloads · Current v", env!("CARGO_PKG_VERSION"))) }


#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switches_both_ways() {
        init(1, false); assert_eq!(app(), "喵随"); assert_eq!(size_name(4), "特大");
        assert_eq!(coat(9, crate::cat::COATS[9].name), "金渐层");
        assert_eq!(coat(10, crate::cat::COATS[10].name), "德文卷毛猫");
        assert_eq!(coat(11, crate::cat::COATS[11].name), "阿比西尼亚猫");
        assert_eq!(coat(12, crate::cat::COATS[12].name), "曼基康");
        assert_eq!(coat(13, crate::cat::COATS[13].name), "奶牛猫");
        assert_eq!(remove_packs(), "删除品种包");
        assert_eq!(remove_pack(12, "曼基康", true), "删除当前品种 · 曼基康…");
        #[cfg(not(target_os = "linux"))]
        assert!(remove_question(12).contains("「曼基康」的品种包并切回橘白虎斑"));
        #[cfg(target_os = "linux")]
        assert_eq!(confirm_switch(), "确认删除并切回橘白虎斑");
        assert_eq!(update_new_menu("v1.1.0"), "发现新版本 v1.1.0 · 安装并重启");
        assert_eq!(update_notify(), "更新推送");
        set(2); assert_eq!(app(), "MeowFollow"); assert_eq!(size_name(4), "Huge"); assert_eq!(speed_name(0), "Slow");
        assert_eq!(coat(9, crate::cat::COATS[9].name), "Golden shaded");
        assert_eq!(coat(10, crate::cat::COATS[10].name), "Devon Rex");
        assert_eq!(coat(11, crate::cat::COATS[11].name), "Abyssinian");
        assert_eq!(coat(12, crate::cat::COATS[12].name), "Munchkin");
        assert_eq!(coat(13, crate::cat::COATS[13].name), "Cow cat");
        assert_eq!(remove_packs(), "Remove coat packs");
        assert_eq!(remove_pack(12, "曼基康", false), "Remove Munchkin");
        #[cfg(not(target_os = "linux"))]
        assert!(remove_question(12).contains("Remove Munchkin and switch to Orange tabby?"));
        #[cfg(target_os = "linux")]
        assert_eq!(confirm_switch(), "Remove and switch to Orange tabby");
        assert_eq!(update_new_menu("v1.1.0"), "Update available v1.1.0 · Install and restart");
        assert_eq!(update_notify(), "Update notifications");
        set(1); assert_eq!(speed_name(0), "慢");
        init(0, true); assert_eq!(app(), "喵随");
        init(0, false); assert_eq!(app(), "MeowFollow");
    }
}
