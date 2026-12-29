//! 每个品种最多一个后台任务。主线程只应用最后一次点选的结果。
use crate::{cat, platform::{self, Event}, update};
use std::{fs, io::{Read, Write}, path::{Path, PathBuf}};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State { Ready, Remote, Loading, Failed, Temporary }

pub struct Packs {
    dir: Option<PathBuf>,
    states: [State; cat::COATS.len()],
    wanted: Option<u8>,
}

impl Packs {
    pub fn new() -> Self {
        let dir = platform::coat_cache_dir();
        let cache = dir.as_deref().filter(|p| valid_dir(p));
        let states = std::array::from_fn(|i| {
            if i == 0 || cache.is_some_and(|p| regular_file(&path(p, i as u8))) {
                State::Ready
            } else { State::Remote }
        });
        Self { dir, states, wanted: None }
    }

    pub fn state(&self, id: usize) -> State { self.states[id] }

    pub fn select(&mut self, id: u8) -> Option<u8> {
        let state = self.states.get_mut(id as usize)?;
        self.wanted = Some(id);
        if *state == State::Loading { return None; }
        if cat::loaded(id.into()).is_some() {
            return self.wanted.take();
        }
        *state = State::Loading;
        let dir = self.dir.clone();
        let started = std::thread::Builder::new().spawn(move || {
            let pack = obtain(dir.as_deref(), id, || {
                platform::http_get(&format!("https://meowf.lwertp.com/coats/v1/{id}.txt"), cat::MAX_PACK)
            });
            let cached = pack.is_some_and(|(coat, saved)| cat::register(coat) && saved);
            platform::post(Event::Coat(id, cached));
        });
        if started.is_err() {
            *state = State::Failed;
            self.wanted = None;
        }
        None
    }

    pub fn complete(&mut self, id: u8, cached: bool) -> Option<u8> {
        let state = self.states.get_mut(id as usize)?;
        if *state != State::Loading { return None; }
        let loaded = cat::loaded(id.into()).is_some();
        *state = if !loaded { State::Failed } else if cached { State::Ready } else { State::Temporary };
        if self.wanted != Some(id) { return None; }
        self.wanted.take().filter(|_| loaded)
    }
}

fn verified(id: u8, data: &[u8]) -> Option<cat::Coat> {
    let entry = cat::COATS.get(id as usize)?;
    if data.len() > cat::MAX_PACK || update::sha256(data)? != update::hex::<32>(entry.sha256)? {
        return None;
    }
    cat::parse(id, data)
}

fn path(dir: &Path, id: u8) -> PathBuf { dir.join(format!("{id}.txt")) }

// 不沿着缓存子目录或文件上的符号链接、Windows 目录联接读写。
fn plain(p: &Path) -> Option<fs::Metadata> {
    let m = p.symlink_metadata().ok()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return None;
        }
    }
    (!m.is_symlink()).then_some(m)
}

fn valid_dir(dir: &Path) -> bool {
    dir.parent().and_then(plain).is_some_and(|m| m.is_dir()) && plain(dir).is_some_and(|m| m.is_dir())
}

fn regular_file(p: &Path) -> bool {
    plain(p).is_some_and(|m| m.is_file() && m.len() <= cat::MAX_PACK as u64)
}

fn read(dir: &Path, id: u8) -> Option<cat::Coat> {
    let p = path(dir, id);
    if !valid_dir(dir) || !regular_file(&p) { return None; }
    let mut data = Vec::new();
    fs::File::open(p).ok()?.take(cat::MAX_PACK as u64 + 1).read_to_end(&mut data).ok()?;
    verified(id, &data)
}

fn save(dir: &Path, id: u8, data: &[u8]) -> Option<()> {
    let parent = dir.parent()?;
    fs::create_dir_all(parent).ok()?;
    if !plain(parent)?.is_dir() { return None; }
    fs::create_dir_all(dir).ok()?;
    if !valid_dir(dir) { return None; }
    let dest = path(dir, id);
    if dest.symlink_metadata().is_ok() && !plain(&dest)?.is_file() { return None; }
    let tmp = dir.join(format!(".{id}.{}.tmp", std::process::id()));
    let mut f = fs::File::create_new(&tmp).ok()?;
    let written = f.write_all(data);
    drop(f);
    if written.and_then(|_| fs::rename(&tmp, dest)).is_err() {
        let _ = fs::remove_file(tmp);
        return None;
    }
    Some(())
}

fn obtain(dir: Option<&Path>, id: u8, fetch: impl FnOnce() -> Option<Vec<u8>>) -> Option<(cat::Coat, bool)> {
    if let Some(coat) = dir.and_then(|p| read(p, id)) { return Some((coat, true)); }
    let data = fetch()?;
    let coat = verified(id, &data)?;
    Some((coat, dir.and_then(|p| save(p, id, &data)).is_some()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pack_matches_its_pinned_digest() {
        for i in 1..cat::COATS.len() {
            let id = i as u8;
            assert_eq!(verified(id, cat::PACKS[i]).unwrap().kind, id);
            let mut changed = cat::PACKS[i].to_vec();
            let last = changed.len()-3;
            changed[last] ^= 1;
            assert!(verified(id, &changed).is_none());
        }
    }

    #[test]
    fn cache_is_lazy_offline_reusable_and_self_healing() {
        let root = std::env::temp_dir().join(format!("meow-coats-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let dir = root.join("MeowFollow-coats").join("v1");
        let load = |fetch| obtain(Some(&dir), 12, fetch);
        let fetch = || Some(cat::PACKS[12].to_vec());
        assert!(obtain(Some(&dir), 12, || Some(cat::PACKS[11].to_vec())).is_none());
        assert!(!dir.exists());
        assert!(!obtain(None, 12, fetch).unwrap().1);
        assert!(load(fetch).unwrap().1);
        let p = path(&dir, 12);
        assert_eq!(obtain(Some(&dir), 12, || panic!("offline")).unwrap().0.kind, 12);
        for bad in [vec![0; cat::MAX_PACK+1], cat::PACKS[1].to_vec()] {
            fs::write(&p, bad).unwrap();
            assert!(obtain(Some(&dir), 12, || None).is_none());
            assert!(load(fetch).unwrap().1);
            assert_eq!(fs::read(&p).unwrap(), cat::PACKS[12]);
        }
        assert_eq!(dir.read_dir().unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_last_choice_switches_even_if_downloads_finish_out_of_order() {
        let mut packs = Packs::new();
        cat::fixture(11);
        cat::fixture(12);
        packs.states[11] = State::Loading;
        packs.states[12] = State::Loading;
        assert_eq!(packs.select(11), None);
        assert_eq!(packs.select(12), None);
        assert_eq!(packs.complete(11, true), None);
        assert_eq!(packs.complete(12, false), Some(12));
        assert_eq!(packs.state(12), State::Temporary);
        packs.states[11] = State::Loading;
        assert_eq!(packs.select(11), None);
        assert_eq!(packs.select(0), Some(0));
        assert_eq!(packs.complete(11, true), None);
        assert_eq!(packs.select(11), Some(11));
    }
}
