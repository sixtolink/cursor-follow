//! 更新检查：读取 GitHub releases/latest 的版本号，与当前版本比较；只读，不改任何文件。
//! 托盘「检查更新」与每 24 小时的自动检查都走这里；结果通过 WM_UPDATE 投递回窗口线程。
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering::Relaxed};
use std::sync::Mutex;
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const RELEASE_URL: &str = "https://github.com/sixtolink/cursor-follow/releases/latest";
const API_HOST: &str = "github.com";
const API_PATH: &str = "/repos/sixtolink/cursor-follow/releases/latest";
pub const WM_UPDATE: u32 = WM_APP + 3;
pub const IDLE: i32 = 0; pub const CHECKING: i32 = 1; pub const LATEST: i32 = 2; pub const NEW: i32 = 3; pub const FAILED: i32 = 4;

pub static AUTO: AtomicBool = AtomicBool::new(true);
pub static STATE: AtomicI32 = AtomicI32::new(IDLE);
pub static TARGET: AtomicIsize = AtomicIsize::new(0);
pub static VER: Mutex<Option<String>> = Mutex::new(None);

/// 比较 "v1.2.3" 与 "1.2.4"；解析不了的当旧版。
pub fn newer(latest: &str, current: &str) -> bool {
    let parse = |s: &str| -> Option<Vec<u32>> {
        let core = s.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next()?;
        core.split('.').map(|p| p.trim().parse::<u32>().ok()).collect()
    };
    match (parse(latest), parse(current)) { (Some(l), Some(c)) => l > c, _ => false }
}

pub fn spawn_check() {
    if STATE.load(Relaxed) == CHECKING { return; }
    STATE.store(CHECKING, Relaxed);
    std::thread::spawn(|| {
        let latest = fetch_latest_tag();
        let (state, ver) = match latest {
            Some(tag) if newer(&tag, env!("CARGO_PKG_VERSION")) => (NEW, Some(tag)),
            Some(_) => (LATEST, None),
            None => (FAILED, None),
        };
        if let Ok(mut g) = VER.lock() { *g = ver; }
        STATE.store(state, Relaxed);
        let target = TARGET.load(Relaxed); if target != 0 { unsafe { PostMessageW(target as _, WM_UPDATE, 0, 0); } }
    });
}

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }

/// WinHTTP GET，5 秒超时，走系统代理设置；返回 tag_name。
fn fetch_latest_tag() -> Option<String> {
    unsafe {
        let session = WinHttpOpen(wide("MeowFollow-update").as_ptr(), WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, std::ptr::null(), std::ptr::null(), 0);
        if session == Default::default() { return None; }
        WinHttpSetTimeouts(session, 5000, 5000, 5000, 5000);
        let connect = WinHttpConnect(session, wide(API_HOST).as_ptr(), 443, 0);
        if connect == Default::default() { WinHttpCloseHandle(session); return None; }
        let request = WinHttpOpenRequest(connect, wide("GET").as_ptr(), wide(API_PATH).as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), WINHTTP_FLAG_SECURE);
        let ok = request != Default::default() && WinHttpSendRequest(request, std::ptr::null(), 0, std::ptr::null_mut(), 0, 0, 0) != 0 && WinHttpReceiveResponse(request, std::ptr::null_mut()) != 0;
        let mut body: Vec<u8> = Vec::new();
        if ok {
            loop {
                let mut avail: u32 = 0;
                if WinHttpQueryDataAvailable(request, &mut avail) == 0 || avail == 0 { break; }
                let mut buf = vec![0u8; avail as usize]; let mut read: u32 = 0;
                if WinHttpReadData(request, buf.as_mut_ptr() as _, avail, &mut read) == 0 || read == 0 { break; }
                body.extend_from_slice(&buf[..read as usize]);
                if body.len() > 1 << 20 { break; }
            }
        }
        if request != Default::default() { WinHttpCloseHandle(request); }
        WinHttpCloseHandle(connect); WinHttpCloseHandle(session);
        let text = String::from_utf8_lossy(&body);
        let i = text.find("\"tag_name\"")?;
        let rest = &text[i + 11..]; let a = rest.find('"')? + 1; let b = rest[a..].find('"')? + a;
        Some(rest[a..b].to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compares_versions() {
        assert!(newer("v0.6.0", "0.5.0")); assert!(!newer("v0.5.0", "0.5.0")); assert!(!newer("v0.4.9", "0.5.0"));
        assert!(newer("v1.0.0-rc1", "0.9.0")); assert!(!newer("garbage", "0.5.0"));
    }
}
