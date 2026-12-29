//! 每个品种最多一个后台任务。主线程只应用最后一次点选的结果。
use crate::{cat, platform::{self, Event}, update};
use std::{fs, io::{self, ErrorKind, Read, Write}, path::{Path, PathBuf}};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State { Ready, Remote, Loading, Failed, Temporary }

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RemoveError { InvalidPack, File, Settings, Restore }

pub struct Packs {
    dir: Option<PathBuf>,
    states: [State; cat::COATS.len()],
    wanted: Option<u8>,
}

impl Packs {
    pub fn new() -> Self {
        Self::in_dir(platform::coat_cache_dir())
    }

    pub(super) fn in_dir(dir: Option<PathBuf>) -> Self {
        let cache = dir.as_deref().filter(|p| valid_dir(p).is_ok());
        let states = std::array::from_fn(|i| {
            if i == 0 { return State::Ready; }
            let Some(dir) = cache else { return State::Remote };
            // 启动时只辨认分包格式，不为每个未选用的品种启动一次 openssl。
            match read_bytes(dir, i as u8) {
                Ok(data) if cat::parse(i as u8, &data).is_some() => State::Ready,
                Err(e) if e.kind() == ErrorKind::NotFound => State::Remote,
                _ => State::Failed,
            }
        });
        Self { dir, states, wanted: None }
    }

    pub fn state(&self, id: usize) -> State { self.states[id] }

    pub fn removable(&self, id: usize) -> bool {
        id != 0 && self.states.get(id) == Some(&State::Ready)
    }

    // 先校验、再保存替代选择，最后只删除刚才核对过的那份内容。
    pub fn remove(&mut self, id: u8, current: i32, saved: i32, mut persist: impl FnMut(i32) -> bool)
        -> Result<(), RemoveError>
    {
        use RemoveError::*;
        if !self.removable(id as usize) { return Err(InvalidPack); }
        let dir = self.dir.as_deref().ok_or(File)?;
        let original = match read_bytes(dir, id) {
            Ok(data) if verified(id, &data).is_some() => Some(data),
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(e) if e.kind() != ErrorKind::InvalidData => return Err(File),
            _ => {
                self.states[id as usize] = State::Failed;
                return Err(InvalidPack);
            }
        };

        // 切换时设置可能没写成功，当前外观和下次启动的选择不一定相同。
        let active = current == i32::from(id);
        let next = if active { 0 } else { current };
        let change = (active || saved == i32::from(id)) && saved != next;
        if change && !persist(next) { return Err(Settings); }

        let result = match read_bytes(dir, id) {
            Ok(data) if Some(&data) == original.as_ref() => fs::remove_file(path(dir, id)),
            Ok(_) => Err(ErrorKind::InvalidData.into()),
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            if e.kind() != ErrorKind::NotFound {
                let error = if e.kind() == ErrorKind::InvalidData {
                    self.states[id as usize] = State::Failed;
                    InvalidPack
                } else { File };
                if change && !persist(saved) { return Err(Restore); }
                return Err(error);
            }
        }
        self.states[id as usize] = State::Remote;
        if active { self.wanted = None; }
        Ok(())
    }

    pub fn select(&mut self, id: u8) -> Option<u8> {
        self.select_with(id, |dir| std::thread::Builder::new().spawn(move || {
            let pack = obtain(dir.as_deref(), id, || {
                platform::http_get(&format!("https://meowf.lwertp.com/coats/v1/{id}.txt"), cat::MAX_PACK)
            });
            let cached = pack.and_then(|(coat, saved)| cat::register(coat).then_some(saved));
            platform::post(Event::Coat(id, cached));
        }).is_ok())
    }

    fn select_with(&mut self, id: u8, start: impl FnOnce(Option<PathBuf>) -> bool) -> Option<u8> {
        let state = self.states.get_mut(id as usize)?;
        self.wanted = Some(id);
        if *state == State::Loading { return None; }
        // 已删除的包仍可能在渲染器的 OnceLock 中。必须重新获得该包才能再次选择。
        if matches!(*state, State::Ready | State::Temporary) && cat::loaded(id.into()).is_some() {
            return self.wanted.take();
        }
        *state = State::Loading;
        if !start(self.dir.clone()) {
            *state = State::Failed;
            self.wanted = None;
        }
        None
    }

    pub fn complete(&mut self, id: u8, cached: Option<bool>) -> Option<u8> {
        let state = self.states.get_mut(id as usize)?;
        if *state != State::Loading { return None; }
        *state = match cached { Some(true) => State::Ready, Some(false) => State::Temporary, None => State::Failed };
        if self.wanted != Some(id) { return None; }
        self.wanted.take().filter(|_| cached.is_some())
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
fn plain(p: &Path) -> io::Result<fs::Metadata> {
    let m = p.symlink_metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(ErrorKind::InvalidData.into());
        }
    }
    if m.is_symlink() { return Err(ErrorKind::InvalidData.into()); }
    Ok(m)
}

fn valid_dir(dir: &Path) -> io::Result<()> {
    let parent = dir.parent().ok_or(ErrorKind::InvalidInput)?;
    if !plain(parent)?.is_dir() || !plain(dir)?.is_dir() { return Err(ErrorKind::InvalidData.into()); }
    Ok(())
}

fn regular_file(p: &Path) -> io::Result<()> {
    let m = plain(p)?;
    if !m.is_file() || m.len() > cat::MAX_PACK as u64 { return Err(ErrorKind::InvalidData.into()); }
    Ok(())
}

fn read_bytes(dir: &Path, id: u8) -> io::Result<Vec<u8>> {
    let p = path(dir, id);
    valid_dir(dir)?;
    regular_file(&p)?;
    let mut data = Vec::new();
    fs::File::open(p)?.take(cat::MAX_PACK as u64 + 1).read_to_end(&mut data)?;
    Ok(data)
}

fn save(dir: &Path, id: u8, data: &[u8]) -> Option<()> {
    let parent = dir.parent()?;
    fs::create_dir_all(parent).ok()?;
    if !plain(parent).ok()?.is_dir() { return None; }
    fs::create_dir_all(dir).ok()?;
    valid_dir(dir).ok()?;
    let dest = path(dir, id);
    if dest.symlink_metadata().is_ok() && !plain(&dest).ok()?.is_file() { return None; }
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
    if let Some(coat) = dir.and_then(|p| read_bytes(p, id).ok()).and_then(|data| verified(id, &data)) {
        return Some((coat, true));
    }
    let data = fetch()?;
    let coat = verified(id, &data)?;
    Some((coat, dir.and_then(|p| save(p, id, &data)).is_some()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remove_unused(packs: &mut Packs, id: u8) -> bool {
        packs.remove(id, 0, 0, |_| panic!("unrelated setting")).is_ok()
    }

    #[test]
    fn saved_selection_is_protected_even_when_a_different_cat_is_visible() {
        let root = std::env::temp_dir().join(format!("meow-saved-{}", std::process::id()));
        let dir = root.join("MeowFollow-coats/v1");
        save(&dir, 11, cat::PACKS[11]).unwrap();
        save(&dir, 12, cat::PACKS[12]).unwrap();
        let mut packs = Packs::in_dir(Some(dir.clone()));
        assert_eq!(packs.remove(12, 11, 12, |_| false), Err(RemoveError::Settings));
        assert!(packs.removable(12) && path(&dir, 12).exists());
        let mut saved = 12;
        packs.remove(12, 11, saved, |n| { saved = n; true }).unwrap();
        assert_eq!(saved, 11);
        assert!(path(&dir, 11).exists() && !path(&dir, 12).exists());
        assert!(!Packs::in_dir(Some(dir)).removable(12));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn changed_bytes_during_settings_write_abort_removal_and_restore_selection() {
        let root = std::env::temp_dir().join(format!("meow-rollback-{}", std::process::id()));
        let dir = root.join("MeowFollow-coats/v1");
        save(&dir, 12, cat::PACKS[12]).unwrap();
        let mut packs = Packs::in_dir(Some(dir.clone()));
        let mut writes = Vec::new();
        let result = packs.remove(12, 12, 12, |n| {
            writes.push(n);
            if n == 0 { fs::write(path(&dir, 12), cat::PACKS[11]).unwrap(); }
            true
        });
        assert_eq!(result, Err(RemoveError::InvalidPack));
        assert_eq!(writes, [0, 12]);
        assert_eq!(fs::read(path(&dir, 12)).unwrap(), cat::PACKS[11]);
        assert_eq!(packs.state(12), State::Failed);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_removing_the_visible_cat_cancels_a_pending_switch() {
        let root = std::env::temp_dir().join(format!("meow-pending-{}", std::process::id()));
        let dir = root.join("MeowFollow-coats/v1");
        for active in [false, true] {
            save(&dir, 12, cat::PACKS[12]).unwrap();
            let mut packs = Packs::in_dir(Some(dir.clone()));
            assert_eq!(packs.select_with(11, |_| true), None);
            let current = if active { 12 } else { 0 };
            let mut saved = current;
            packs.remove(12, current, saved, |n| { saved = n; true }).unwrap();
            assert_eq!(saved, 0);
            assert_eq!(packs.complete(11, Some(true)), (!active).then_some(11));
            assert_eq!(packs.state(12), State::Remote);
        }
        fs::remove_dir_all(root).unwrap();
    }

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
        assert_eq!(packs.complete(11, Some(true)), None);
        assert_eq!(packs.complete(12, Some(false)), Some(12));
        assert_eq!(packs.state(12), State::Temporary);
        packs.states[11] = State::Loading;
        assert_eq!(packs.select(11), None);
        assert_eq!(packs.select(0), Some(0));
        assert_eq!(packs.complete(11, Some(true)), None);
        assert_eq!(packs.select(11), Some(11));
    }

    #[test]
    fn removing_a_pack_requires_a_fresh_download_even_after_registration() {
        let root = std::env::temp_dir().join(format!("meow-remove-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let dir = root.join("MeowFollow-coats").join("v1");
        save(&dir, 11, cat::PACKS[11]).unwrap();
        save(&dir, 12, cat::PACKS[12]).unwrap();
        fs::write(path(&dir, 0), b"keep").unwrap();
        let mut packs = Packs::in_dir(Some(dir.clone()));
        cat::fixture(12);
        assert_eq!(packs.select(12), Some(12));
        assert!(!remove_unused(&mut packs, 0) && !remove_unused(&mut packs, 255));
        assert!(remove_unused(&mut packs, 12));
        assert!(!path(&dir, 12).exists());
        assert_eq!(fs::read(path(&dir, 0)).unwrap(), b"keep");
        assert_eq!(fs::read(path(&dir, 11)).unwrap(), cat::PACKS[11]);
        assert_eq!(packs.state(12), State::Remote);
        assert_eq!(packs.complete(12, Some(true)), None); // 忽略过期完成消息
        assert_eq!(packs.select_with(12, |_| true), None);
        assert_eq!(packs.state(12), State::Loading);
        assert!(!remove_unused(&mut packs, 12));
        assert_eq!(packs.complete(12, None), None);
        assert_eq!(packs.state(12), State::Failed);
        assert_eq!(packs.select_with(12, |_| true), None);
        assert_eq!(packs.complete(12, Some(false)), Some(12));
        assert_eq!(packs.state(12), State::Temporary);
        assert!(!remove_unused(&mut packs, 12));
        assert_eq!(packs.select(12), Some(12));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn invalid_cache_is_never_offered_for_removal_and_missing_packs_are_forgotten() {
        let root = std::env::temp_dir().join(format!("meow-replaced-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let dir = root.join("MeowFollow-coats").join("v1");
        save(&dir, 11, cat::PACKS[11]).unwrap();
        let mut packs = Packs::in_dir(Some(dir.clone()));
        let p = path(&dir, 11);
        fs::write(&p, b"another file").unwrap();
        assert!(!Packs::in_dir(Some(dir.clone())).removable(11));
        assert!(!remove_unused(&mut packs, 11));
        assert_eq!(fs::read(&p).unwrap(), b"another file");
        assert!(!packs.removable(11));
        assert_eq!(packs.state(11), State::Failed);
        save(&dir, 11, cat::PACKS[11]).unwrap();
        let mut packs = Packs::in_dir(Some(dir.clone()));
        fs::remove_file(&p).unwrap();
        fs::create_dir(&p).unwrap();
        assert!(!remove_unused(&mut packs, 11));
        fs::remove_dir(&p).unwrap();
        save(&dir, 11, cat::PACKS[11]).unwrap();
        let mut packs = Packs::in_dir(Some(dir.clone()));
        fs::remove_file(&p).unwrap();
        assert!(remove_unused(&mut packs, 11));
        assert_eq!(packs.state(11), State::Remote);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn removal_does_not_follow_links_in_the_cache_path() {
        #[cfg(unix)]
        use std::os::unix::fs::{symlink as symlink_dir, symlink as symlink_file};
        #[cfg(windows)]
        use std::os::windows::fs::{symlink_dir, symlink_file};
        let root = std::env::temp_dir().join(format!("meow-links-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let dir = root.join("MeowFollow-coats").join("v1");
        let other = root.join("other");
        save(&dir, 11, cat::PACKS[11]).unwrap();
        let mut packs = Packs::in_dir(Some(dir.clone()));
        fs::rename(&dir, &other).unwrap();
        let link = symlink_dir(&other, &dir);
        // Windows 未启用开发人员模式且没有创建符号链接的权限。
        #[cfg(windows)]
        if link.as_ref().is_err_and(|e| e.raw_os_error() == Some(1314)) {
            fs::remove_dir_all(root).unwrap();
            return;
        }
        link.unwrap();
        assert!(!remove_unused(&mut packs, 11));
        #[cfg(windows)]
        fs::remove_dir(&dir).unwrap();
        #[cfg(unix)]
        fs::remove_file(&dir).unwrap();
        save(&dir, 11, cat::PACKS[11]).unwrap();
        let mut packs = Packs::in_dir(Some(dir.clone()));
        fs::remove_file(path(&dir, 11)).unwrap();
        symlink_file(path(&other, 11), path(&dir, 11)).unwrap();
        assert!(!remove_unused(&mut packs, 11));
        assert!(path(&dir, 11).is_symlink());
        assert_eq!(fs::read(path(&other, 11)).unwrap(), cat::PACKS[11]);
        fs::remove_dir_all(root).unwrap();
    }
}
