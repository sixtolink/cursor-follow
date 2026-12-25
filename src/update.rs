//! 更新检查：读取 GitHub releases/latest 的版本号，与当前版本比较；只读，不改任何文件。
//! 托盘「检查更新」与每 24 小时的自动检查都走这里；结果经 platform::post(Event::Update) 回到主线程，
//! 由平台层在事件循环里派发。HTTP 客户端按平台：Windows WinHTTP（系统代理设置），mac/Linux 纯 Rust（platform::http_get）。
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use std::sync::Mutex;

use crate::platform::{self, Event};

pub const RELEASE_URL: &str = "https://github.com/sixtolink/cursor-follow/releases/latest";
/// GitHub REST API。注意主机必须是 api.github.com：github.com/repos/... 返回 404。
const API_URL: &str = "https://api.github.com/repos/sixtolink/cursor-follow/releases/latest";
pub const IDLE: i32 = 0; pub const CHECKING: i32 = 1; pub const LATEST: i32 = 2; pub const NEW: i32 = 3; pub const FAILED: i32 = 4;

pub static AUTO: AtomicBool = AtomicBool::new(true);
pub static STATE: AtomicI32 = AtomicI32::new(IDLE);
pub static VER: Mutex<Option<String>> = Mutex::new(None);

/// 比较 "v1.2.3" 与 "1.2.4"；解析不了的当旧版。
pub fn newer(latest: &str, current: &str) -> bool {
    let parse = |s: &str| -> Option<Vec<u32>> {
        let core = s.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next()?;
        core.split('.').map(|p| p.trim().parse::<u32>().ok()).collect()
    };
    match (parse(latest), parse(current)) { (Some(l), Some(c)) => l > c, _ => false }
}

/// 从 releases/latest 的 JSON 里取 tag_name；不引 serde，只认 "tag_name" 后第一个字符串。
pub fn parse_tag(body: &str) -> Option<String> {
    let i = body.find("\"tag_name\"")?;
    let rest = &body[i + 11..];
    let a = rest.find('\"')? + 1;
    let b = rest[a..].find('\"')? + a;
    Some(rest[a..b].to_string())
}

pub fn spawn_check() {
    if STATE.load(Relaxed) == CHECKING { return; }
    STATE.store(CHECKING, Relaxed);
    std::thread::spawn(|| {
        let latest = platform::http_get(API_URL).and_then(|body| String::from_utf8(body).ok()).and_then(|text| parse_tag(&text));
        let (state, ver) = match latest {
            Some(tag) if newer(&tag, env!("CARGO_PKG_VERSION")) => (NEW, Some(tag)),
            Some(_) => (LATEST, None),
            None => (FAILED, None),
        };
        if let Ok(mut g) = VER.lock() { *g = ver; }
        STATE.store(state, Relaxed);
        platform::post(Event::Update);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compares_versions() {
        assert!(newer("v0.6.0", "0.5.0")); assert!(!newer("v0.5.0", "0.5.0")); assert!(!newer("v0.4.9", "0.5.0"));
        assert!(newer("v1.0.0-rc1", "0.9.0")); assert!(!newer("garbage", "0.5.0"));
    }
    #[test]
    fn extracts_tag_name_from_release_json() {
        let body = r#"{"url":"https://api.github.com/repos/x/y/releases/1","tag_name":"v0.6.0","name":"0.6.0","body":"fix \"tag_name\" mentions"}"#;
        assert_eq!(parse_tag(body).as_deref(), Some("v0.6.0"));
        assert_eq!(parse_tag("<html>Moved</html>"), None);
        assert_eq!(parse_tag("{\"tag_name\":\"\"}"), Some(String::new()));
    }
}