//! Check a publisher-signed manifest on the website. Both download sources
//! must serve the exact archive selected by that manifest for this platform.
mod install;
mod verify;
pub use install::{acknowledge, Handoff};

use crate::platform::{self, Event};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

pub const RELEASE_URL: &str = "https://meowf.lwertp.com/#download";
const MANIFEST: &str = "https://meowf.lwertp.com/updates.txt";
const DOWNLOADS: [&str; 2] = [
    "https://dl.lwertp.com/meowfollow",
    "https://github.com/sixtolink/cursor-follow/releases/download",
];
const MAX_PACKAGE: usize = 32 * 1024 * 1024;
pub static AUTO: AtomicBool = AtomicBool::new(true);

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Idle,
    Checking,
    Latest,
    Available(String),
    Downloading(String),
    Failed,
    Manual,
    Closed,
}

struct State {
    status: Status,
    ready: Option<install::Prepared>,
    automatic: bool,
}
static STATE: Mutex<State> = Mutex::new(State {
    status: Status::Idle,
    ready: None,
    automatic: false,
});

pub fn status() -> Status {
    STATE.lock().unwrap().status.clone()
}

// No shared scratch name or pre-existing directory. A failed rollback must
// never remove the user's only remaining copy of the previous application.
struct Scratch(PathBuf);

impl Scratch {
    fn create(parent: &Path) -> std::io::Result<Self> {
        use std::time::{SystemTime, UNIX_EPOCH};
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = parent.join(format!(
            ".meowfollow-{:08x}-{stamp:032x}",
            std::process::id()
        ));
        let builder = &mut fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if matches!(self.0.join("previous").try_exists(), Ok(false)) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

fn version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.split('.');
    let mut out = [0; 3];
    for n in &mut out {
        let s = parts.next()?;
        *n = s.parse().ok()?;
        if n.to_string() != s {
            return None;
        }
    }
    parts.next().is_none().then_some(out)
}

fn hex<const N: usize>(s: &str) -> Option<[u8; N]> {
    if s.len() != 2 * N || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut bytes = [0; N];
    for (i, v) in bytes.iter_mut().enumerate() {
        *v = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(bytes)
}

#[derive(Debug)]
struct Release {
    tag: String,
    version: [u32; 3],
    asset: String,
    digest: [u8; 32],
}

fn parse_manifest(raw: &[u8]) -> Option<Release> {
    let text = std::str::from_utf8(raw).ok()?;
    let (sig, body) = text.split_once('\n')?;
    if !verify::signed(body.as_bytes(), &hex(sig)?) {
        return None;
    }

    let mut lines = body.lines();
    let tag = lines.next()?.strip_prefix("MeowFollow/1 ")?;
    let number = version(tag.strip_prefix('v')?)?;
    let mut selected = None;
    for (os, suffix) in [
        ("windows", "win-x64.zip"),
        ("linux", "linux-x64.tar.gz"),
        ("macos", "macos-universal.zip"),
    ] {
        let (sum, name) = lines.next()?.split_once("  ")?;
        if name != format!("MeowFollow-{tag}-{suffix}") {
            return None;
        }
        let digest = hex(sum)?;
        if os == std::env::consts::OS {
            selected = Some(Release {
                tag: tag.into(),
                version: number,
                asset: name.into(),
                digest,
            });
        }
    }
    if lines.next().is_some() {
        return None;
    }
    selected
}

pub fn check(automatic: bool) {
    let mut state = STATE.lock().unwrap();
    if matches!(
        state.status,
        Status::Checking | Status::Downloading(_) | Status::Closed
    ) || (automatic && !AUTO.load(Ordering::Relaxed))
    {
        return;
    }
    // With automatic updates disabled the first click checks, the next installs
    // only the version that was displayed. Recheck the signature on each click.
    let requested = match &state.status {
        Status::Available(tag) if !automatic => Some(tag.clone()),
        _ => None,
    };
    state.automatic = automatic;
    state.status = Status::Checking;
    drop(state);
    platform::post(Event::Update);
    std::thread::spawn(move || {
        let result = fetch(automatic, requested.as_deref()).unwrap_or((Status::Failed, None));
        let mut state = STATE.lock().unwrap();
        if state.status == Status::Closed {
            return;
        }
        if automatic && !AUTO.load(Ordering::Relaxed) {
            state.status = Status::Idle;
        } else {
            (state.status, state.ready) = result;
        }
        drop(state);
        platform::post(Event::Update);
    });
}

fn decision(release: &Release, automatic: bool, requested: Option<&str>) -> Status {
    if version(env!("CARGO_PKG_VERSION")).is_none_or(|current| release.version <= current) {
        Status::Latest
    } else if !automatic && requested != Some(release.tag.as_str()) {
        Status::Available(release.tag.clone())
    } else {
        Status::Downloading(release.tag.clone())
    }
}

fn download_package(
    release: &Release,
    mut get: impl FnMut(&str, usize) -> Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    for source in DOWNLOADS {
        let url = format!("{source}/{}/{}", release.tag, release.asset);
        if let Some(bytes) = get(&url, MAX_PACKAGE) {
            if verify::sha256(&bytes)? == release.digest {
                return Some(bytes);
            }
        }
    }
    None
}

fn fetch(automatic: bool, requested: Option<&str>) -> Option<(Status, Option<install::Prepared>)> {
    let release = parse_manifest(&platform::http_get(MANIFEST, 4096)?)?;
    let progress = decision(&release, automatic, requested);
    if !matches!(progress, Status::Downloading(_)) {
        return Some((progress, None));
    }
    if automatic && !AUTO.load(Ordering::Relaxed) {
        return None;
    }
    if !cfg!(any(
        target_arch = "x86_64",
        all(target_os = "macos", target_arch = "aarch64")
    )) {
        return Some((Status::Manual, None));
    }
    {
        let mut state = STATE.lock().unwrap();
        if state.status == Status::Closed {
            return None;
        }
        state.status = progress.clone();
    }
    platform::post(Event::Update);
    let bytes = download_package(&release, |url, limit| {
        if (automatic && !AUTO.load(Ordering::Relaxed))
            || STATE.lock().unwrap().status == Status::Closed
        {
            return None;
        }
        platform::http_get(url, limit)
    })?;
    if automatic && !AUTO.load(Ordering::Relaxed) {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    Some(match install::prepare(&exe, &bytes, release.tag) {
        Ok(prepared) => (progress, Some(prepared)),
        Err(_) => (Status::Manual, None),
    })
}

pub fn activate() -> Option<Handoff> {
    let mut state = STATE.lock().unwrap();
    let prepared = state.ready.take()?;
    if state.automatic && !AUTO.load(Ordering::Relaxed) {
        state.status = Status::Idle;
        return None;
    }
    match prepared.activate() {
        Ok(swap) => Some(swap),
        Err(_) => {
            state.status = Status::Manual;
            None
        }
    }
}

pub fn close() {
    let mut state = STATE.lock().unwrap();
    state.status = Status::Closed;
    state.ready = None;
}

pub fn rolled_back() {
    STATE.lock().unwrap().status = Status::Manual;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_stable_numeric_versions_are_accepted() {
        assert!(version("1.10.0") > version("1.9.9"));
        for invalid in [
            "1.09.2",
            "1.2",
            "1.2.3-rc",
            "v1.2.3",
            "2.3.4/../",
            "1.2.3.4",
            "1.+2.3",
        ] {
            assert!(version(invalid).is_none());
        }
    }

    #[test]
    fn manual_install_requires_confirmation_of_the_same_version() {
        let mut r = Release {
            tag: "v999.1.0".into(),
            version: [999, 1, 0],
            asset: String::new(),
            digest: [0; 32],
        };
        assert_eq!(decision(&r, false, None), Status::Available(r.tag.clone()));
        assert_eq!(
            decision(&r, false, Some("v999.0.0")),
            Status::Available(r.tag.clone())
        );
        assert_eq!(
            decision(&r, false, Some(&r.tag)),
            Status::Downloading(r.tag.clone())
        );
        assert_eq!(decision(&r, true, None), Status::Downloading(r.tag.clone()));
        for version in [[0; 3], version(env!("CARGO_PKG_VERSION")).unwrap()] {
            r.version = version;
            assert_eq!(decision(&r, true, None), Status::Latest);
            assert_eq!(decision(&r, false, Some(&r.tag)), Status::Latest);
        }
    }

    #[test]
    fn download_prefers_the_mirror_and_retries_only_the_same_package() {
        let text = include_str!("update/test-v0.7.0.txt").replace("\r\n", "\n");
        let mut release = parse_manifest(text.as_bytes()).unwrap();
        let valid = b"expected package".to_vec();
        release.digest = verify::sha256(&valid).unwrap();
        let primary = format!("https://dl.lwertp.com/meowfollow/v0.7.0/{}", release.asset);
        let backup = format!(
            "https://github.com/sixtolink/cursor-follow/releases/download/v0.7.0/{}",
            release.asset
        );
        assert_eq!(RELEASE_URL, "https://meowf.lwertp.com/#download");
        for (responses, success) in [
            (vec![Some(valid.clone())], true),
            (vec![None, Some(valid.clone())], true),
            (vec![Some(vec![1]), Some(valid.clone())], true),
            (vec![None, None], false),
            (vec![Some(vec![1]), Some(vec![2])], false),
        ] {
            let mut expected = [primary.as_str(), backup.as_str()]
                .into_iter()
                .zip(responses);
            let package = download_package(&release, |url, limit| {
                let (source, response) = expected.next().expect("unexpected extra request");
                assert_eq!(url, source);
                assert_eq!(limit, MAX_PACKAGE);
                response
            });
            assert!(expected.next().is_none());
            assert_eq!(package, success.then(|| valid.clone()));
        }
    }

    #[test]
    fn signed_fixture_selects_this_platform_and_rejects_tampering() {
        let text = include_str!("update/test-v0.7.0.txt").replace("\r\n", "\n");
        let release = parse_manifest(text.as_bytes()).unwrap();
        assert_eq!(release.tag, "v0.7.0");
        assert!(release.version < version(env!("CARGO_PKG_VERSION")).unwrap());
        assert!(release.asset.contains(if cfg!(windows) {
            "win-x64"
        } else {
            std::env::consts::OS
        }));
        assert!(parse_manifest(text.replace("v0.7.0", "v9.9.9").as_bytes()).is_none());
        assert!(parse_manifest(text[1..].as_bytes()).is_none());
        assert!(parse_manifest(text.trim_end().as_bytes()).is_none());
        assert!(parse_manifest(&[0xff]).is_none());
        let mut broken = text.into_bytes();
        broken[9] ^= 1;
        assert!(parse_manifest(&broken).is_none());
        assert_eq!(
            verify::sha256(b"abc"),
            hex("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
    }
}
