//! Check a publisher-signed manifest on the website. Both download sources
//! must serve the exact archive selected by that manifest for this platform.
mod install;
mod verify;
pub(crate) use verify::sha256;
pub use install::{acknowledge, Handoff};

use crate::platform::{self, Event};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    Mutex,
};
use std::time::{Duration, Instant};

pub const RELEASE_URL: &str = "https://meowf.lwertp.com/#download";
pub const NOTES_URL: &str = "https://meowf.lwertp.com/#changelog";
const MANIFEST: &str = "https://meowf.lwertp.com/updates.txt";
const MAX_MANIFEST: usize = 4096;
const DOWNLOADS: [&str; 2] = [
    "https://dl.lwertp.com/meowfollow",
    "https://github.com/sixtolink/cursor-follow/releases/download",
];
const MAX_PACKAGE: usize = 32 * 1024 * 1024;
pub static AUTO: AtomicBool = AtomicBool::new(true);
pub static NOTIFY: AtomicBool = AtomicBool::new(true);

#[derive(Debug, PartialEq)]
pub enum Check {
    Automatic,
    Notify,
    Manual,
    Install(String),
}

// Both modes share one manifest fetch when due at the same time. Notification
// polls never advance the automatic installation deadline.
pub struct Schedule {
    auto_at: Instant,
    notify_at: Instant,
}

impl Schedule {
    pub fn starting(at: Instant) -> Self {
        Self {
            auto_at: at,
            notify_at: at,
        }
    }

    pub fn record(&mut self, now: Instant, request: &Check) {
        if *request == Check::Automatic {
            self.auto_at = now + Duration::from_secs(86400);
        }
        self.notify_at = now + Duration::from_secs(3600);
    }

    pub fn due(&self, now: Instant, auto: bool, notify: bool) -> Option<Check> {
        if auto && now >= self.auto_at {
            Some(Check::Automatic)
        } else if notify && now >= self.notify_at {
            Some(Check::Notify)
        } else {
            None
        }
    }
}

impl Check {
    fn enabled(&self) -> bool {
        match self {
            Self::Automatic => AUTO.load(Ordering::Relaxed),
            Self::Notify => NOTIFY.load(Ordering::Relaxed),
            Self::Manual | Self::Install(_) => true,
        }
    }
}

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
        // Concurrent checks may see the same clock tick. Keep the 32-hex
        // suffix understood by the Windows handoff protocol.
        static SEQUENCE: AtomicU32 = AtomicU32::new(0);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = parent.join(format!(
            ".meowfollow-{:08x}-{stamp:024x}{:08x}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed),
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

pub(crate) fn hex<const N: usize>(s: &str) -> Option<[u8; N]> {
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

fn parse_manifest(raw: &[u8], platform: &str) -> Option<Release> {
    if raw.len() > MAX_MANIFEST || !raw.is_ascii() {
        return None;
    }
    let text = std::str::from_utf8(raw).ok()?;
    let (sig, body) = text.split_once('\n')?;
    if !verify::signed(body.as_bytes(), &hex(sig)?) {
        return None;
    }

    // Exactly four LF-terminated lines. Never normalize signed bytes.
    let mut lines = body.strip_suffix('\n')?.split('\n');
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
        if os == platform {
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

pub fn check(request: Check) {
    let mut state = STATE.lock().unwrap();
    if matches!(
        state.status,
        Status::Checking | Status::Downloading(_) | Status::Closed
    ) || !request.enabled()
    {
        return;
    }
    // Only the install command carries the tag shown in the menu. A timed
    // check can never stand in for the user's second click.
    state.automatic = request == Check::Automatic;
    let previous = std::mem::replace(&mut state.status, Status::Checking);
    drop(state);
    platform::post(Event::Update);
    std::thread::spawn(move || {
        let result = fetch(&request);
        let mut state = STATE.lock().unwrap();
        if state.status == Status::Closed {
            return;
        }
        if !request.enabled() {
            state.status = previous;
        } else if let Some(result) = result {
            (state.status, state.ready) = result;
        } else if request == Check::Notify {
            // A transient network error must not erase a verified offer.
            state.status = previous;
        } else {
            state.status = Status::Failed;
        }
        drop(state);
        platform::post(Event::Update);
    });
}

fn decision(release: &Release, request: &Check) -> Status {
    if version(env!("CARGO_PKG_VERSION")).is_none_or(|current| release.version <= current) {
        Status::Latest
    } else if *request == Check::Automatic
        || matches!(request, Check::Install(tag) if *tag == release.tag)
    {
        Status::Downloading(release.tag.clone())
    } else {
        Status::Available(release.tag.clone())
    }
}

fn download_package(
    release: &Release,
    mut get: impl FnMut(&str, usize) -> Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    for source in DOWNLOADS {
        let url = format!("{source}/{}/{}", release.tag, release.asset);
        if let Some(bytes) = get(&url, MAX_PACKAGE) {
            if !(1..=MAX_PACKAGE).contains(&bytes.len()) {
                continue;
            }
            if verify::sha256(&bytes)? == release.digest {
                return Some(bytes);
            }
        }
    }
    None
}

fn fetch(request: &Check) -> Option<(Status, Option<install::Prepared>)> {
    let raw = platform::http_get(MANIFEST, MAX_MANIFEST)?;
    let release = parse_manifest(&raw, std::env::consts::OS)?;
    let progress = decision(&release, request);
    if !matches!(progress, Status::Downloading(_)) {
        return Some((progress, None));
    }
    if !request.enabled() {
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
        if !request.enabled() || STATE.lock().unwrap().status == Status::Closed {
            return None;
        }
        platform::http_get(url, limit)
    })?;
    if !request.enabled() || STATE.lock().unwrap().status == Status::Closed {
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
    fn notification_polls_never_accelerate_auto_installation() {
        let start = Instant::now();
        let mut schedule = Schedule::starting(start);
        assert_eq!(schedule.due(start, false, false), None);
        assert_eq!(schedule.due(start, false, true), Some(Check::Notify));
        assert_eq!(schedule.due(start, true, false), Some(Check::Automatic));
        assert_eq!(schedule.due(start, true, true), Some(Check::Automatic));
        schedule.record(start, &Check::Automatic);
        assert_eq!(schedule.due(start, true, true), None);
        for hour in 1..24 {
            let now = start + Duration::from_secs(hour * 3600);
            assert_eq!(schedule.due(now, true, false), None);
            assert_eq!(schedule.due(now, true, true), Some(Check::Notify));
            schedule.record(now, &Check::Notify);
            assert_eq!(schedule.due(now, true, true), None);
        }
        let tomorrow = start + Duration::from_secs(86400);
        assert_eq!(schedule.due(tomorrow, true, true), Some(Check::Automatic));
    }

    #[test]
    fn manual_install_requires_confirmation_of_the_same_version() {
        let mut r = Release {
            tag: "v999.1.0".into(),
            version: [999, 1, 0],
            asset: String::new(),
            digest: [0; 32],
        };
        assert_eq!(
            decision(&r, &Check::Manual),
            Status::Available(r.tag.clone())
        );
        assert_eq!(
            decision(&r, &Check::Notify),
            Status::Available(r.tag.clone())
        );
        assert_eq!(
            decision(&r, &Check::Install("v999.0.0".into())),
            Status::Available(r.tag.clone())
        );
        assert_eq!(
            decision(&r, &Check::Install(r.tag.clone())),
            Status::Downloading(r.tag.clone())
        );
        assert_eq!(
            decision(&r, &Check::Automatic),
            Status::Downloading(r.tag.clone())
        );
        for version in [[0; 3], version(env!("CARGO_PKG_VERSION")).unwrap()] {
            r.version = version;
            assert_eq!(decision(&r, &Check::Automatic), Status::Latest);
            assert_eq!(decision(&r, &Check::Notify), Status::Latest);
            assert_eq!(decision(&r, &Check::Install(r.tag.clone())), Status::Latest);
        }
    }

    #[test]
    fn download_prefers_the_mirror_and_retries_only_the_same_package() {
        assert_eq!(RELEASE_URL, "https://meowf.lwertp.com/#download");
        assert_eq!(NOTES_URL, "https://meowf.lwertp.com/#changelog");
        assert_eq!(MANIFEST, "https://meowf.lwertp.com/updates.txt");
        assert!(!platform::allow_redirects(MANIFEST));
        let fixture = include_str!("update/test-v0.7.0.txt");
        for (os, suffix) in [
            ("windows", "win-x64.zip"),
            ("linux", "linux-x64.tar.gz"),
            ("macos", "macos-universal.zip"),
        ] {
            let mut release = parse_manifest(fixture.as_bytes(), os).unwrap();
            assert_eq!(release.asset, format!("MeowFollow-v0.7.0-{suffix}"));
            let line = fixture.lines().find(|line| line.ends_with(suffix)).unwrap();
            assert_eq!(hex(&line[..64]), Some(release.digest));
            exercise_download(&mut release);
        }
    }

    fn exercise_download(release: &mut Release) {
        let valid = b"expected package".to_vec();
        release.digest = verify::sha256(&valid).unwrap();
        let primary = format!("https://dl.lwertp.com/meowfollow/v0.7.0/{}", release.asset);
        let backup = format!(
            "https://github.com/sixtolink/cursor-follow/releases/download/v0.7.0/{}",
            release.asset
        );
        assert!(!platform::allow_redirects(&primary));
        assert!(platform::allow_redirects(&backup));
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
            let package = download_package(release, |url, limit| {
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
    fn invalid_package_sizes_are_rejected_even_if_the_digest_matches() {
        let mut release =
            parse_manifest(include_bytes!("update/test-v0.7.0.txt"), "windows").unwrap();
        release.digest = verify::sha256(&[]).unwrap();
        assert!(download_package(&release, |_, _| Some(vec![])).is_none());

        // SHA-256 of 32 MiB + 1 zero bytes. No large hash needed in the test.
        release.digest =
            hex("bdf7fbb54387c24608fd757a1b31c32cabcd7b6bee8ff3345c897139fffc072a").unwrap();
        let mut oversized = Some(vec![0; 32 * 1024 * 1024 + 1]);
        assert!(download_package(&release, |_, limit| {
            assert_eq!(limit, 32 * 1024 * 1024);
            oversized.take()
        })
        .is_none());
    }

    #[test]
    fn signed_fixture_selects_this_platform_and_rejects_tampering() {
        let text = include_str!("update/test-v0.7.0.txt");
        let parse = |raw: &[u8]| parse_manifest(raw, std::env::consts::OS);
        let release = parse(text.as_bytes()).unwrap();
        assert_eq!(release.tag, "v0.7.0");
        assert!(release.version < version(env!("CARGO_PKG_VERSION")).unwrap());
        assert!(release.asset.contains(if cfg!(windows) {
            "win-x64"
        } else {
            std::env::consts::OS
        }));
        assert!(parse_manifest(text.as_bytes(), "unknown").is_none());
        assert!(parse(text.replace("v0.7.0", "v9.9.9").as_bytes()).is_none());
        assert!(parse(&text.as_bytes()[1..]).is_none());
        assert!(parse(text.trim_end().as_bytes()).is_none());
        assert!(parse(text.replace('\n', "\r\n").as_bytes()).is_none());
        assert!(parse(format!("{text}\n").as_bytes()).is_none());
        assert!(parse(&[0xff]).is_none());
        let mut broken = text.as_bytes().to_vec();
        broken[9] ^= 1;
        assert!(parse(&broken).is_none());
        assert_eq!(
            verify::sha256(b"abc"),
            hex("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
    }
}
