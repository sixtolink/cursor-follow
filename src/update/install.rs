//! Stage a verified package beside this executable. Keep the old copy until
//! the replacement has opened the desktop and reported the expected version.
use super::Scratch;
use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

pub(super) struct Prepared {
    dir: Scratch,
    exe: PathBuf,
    target: PathBuf,
    next: PathBuf,
    tag: String,
}

pub struct Handoff(Prepared);

fn run(dir: &Path, cmd: &mut Command) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    let ok = cmd
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?
        .success();
    if ok {
        Ok(())
    } else {
        Err(io::Error::other("invalid package"))
    }
}

#[cfg(windows)]
fn unpack(dir: &Path) -> io::Result<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut system = [0; 512];
    let n = unsafe { GetSystemDirectoryW(system.as_mut_ptr(), system.len() as u32) } as usize;
    if n == 0 || n >= system.len() {
        return Err(io::Error::other("missing system directory"));
    }
    let tar = PathBuf::from(std::ffi::OsString::from_wide(&system[..n])).join("tar.exe");
    run(
        dir,
        Command::new(tar).args(["-xf", "archive", "MeowFollow.exe"]),
    )?;
    Ok(dir.join("MeowFollow.exe"))
}

#[cfg(target_os = "linux")]
fn unpack(dir: &Path) -> io::Result<PathBuf> {
    run(
        dir,
        Command::new("/usr/bin/tar")
            .env_remove("TAR_OPTIONS")
            .args(["-xzf", "archive", "MeowFollow"]),
    )?;
    Ok(dir.join("MeowFollow"))
}

#[cfg(target_os = "macos")]
fn unpack(dir: &Path) -> io::Result<PathBuf> {
    run(
        dir,
        Command::new("/usr/bin/ditto").args(["-x", "-k", "archive", "."]),
    )?;
    run(
        dir,
        Command::new("/usr/bin/codesign").args(["--verify", "--strict", "MeowFollow.app"]),
    )?;
    Ok(dir.join("MeowFollow.app"))
}

pub(super) fn prepare(exe: &Path, bytes: &[u8], tag: String) -> io::Result<Prepared> {
    #[cfg(target_os = "macos")]
    let target = exe
        .ancestors()
        .nth(3)
        .filter(|_| exe.ends_with("MeowFollow.app/Contents/MacOS/MeowFollow"))
        .ok_or_else(|| io::Error::other("not installed as an app"))?;
    #[cfg(not(target_os = "macos"))]
    let target = exe;
    let meta = target.symlink_metadata()?;
    if meta.is_symlink() || meta.permissions().readonly() {
        return Err(io::Error::other("not a writable installation"));
    }
    let dir = Scratch::create(
        target
            .parent()
            .ok_or_else(|| io::Error::other("no parent"))?,
    )?;
    let archive = dir.0.join("archive");
    fs::write(&archive, bytes)?;
    let next = unpack(&dir.0)?;
    fs::remove_file(archive)?;
    #[cfg(target_os = "macos")]
    let binary = next.join("Contents/MacOS/MeowFollow");
    #[cfg(not(target_os = "macos"))]
    let binary = &next;
    let meta = binary.symlink_metadata()?;
    if !meta.is_file() || meta.len() == 0 {
        return Err(io::Error::other("missing executable"));
    }
    Ok(Prepared {
        dir,
        exe: exe.into(),
        target: target.into(),
        next,
        tag,
    })
}

impl Prepared {
    pub(super) fn activate(self) -> io::Result<Handoff> {
        let previous = self.dir.0.join("previous");
        // Linux can replace the executable atomically. Windows allows moving
        // the running image but can't overwrite it. On macOS move the bundle.
        #[cfg(target_os = "linux")]
        fs::hard_link(&self.target, &previous)?;
        #[cfg(not(target_os = "linux"))]
        fs::rename(&self.target, &previous)?;
        if let Err(e) = fs::rename(&self.next, &self.target) {
            #[cfg(target_os = "linux")]
            let _ = fs::remove_file(previous);
            #[cfg(not(target_os = "linux"))]
            let _ = fs::rename(previous, &self.target);
            return Err(e);
        }
        Ok(Handoff(self))
    }
}

fn flag(after: bool, hidden: bool) -> &'static str {
    match (after, hidden) {
        (true, false) => "--after-update",
        (true, true) => "--after-update-hidden",
        (false, false) => "--update-rollback",
        (false, true) => "--update-rollback-hidden",
    }
}

impl Handoff {
    fn launch(&self, hidden: bool) -> io::Result<()> {
        let mut child = Command::new(&self.0.exe)
            .arg(flag(true, hidden))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let pipe = child.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let mut ack = String::new();
            let _ = BufReader::new(pipe).read_line(&mut ack);
            let _ = tx.send(ack);
        });
        if rx.recv_timeout(Duration::from_secs(20)).ok() == Some(format!("READY {}\n", self.0.tag))
            && matches!(child.try_wait(), Ok(None))
        {
            #[cfg(windows)]
            {
                // Windows releases the old image only when this process exits.
                let name = self.0.dir.0.file_name().unwrap().to_string_lossy();
                let _ = writeln!(child.stdin.take().unwrap(), "{name}");
            }
            #[cfg(unix)]
            {
                let previous = self.0.dir.0.join("previous");
                if previous.is_dir() {
                    let _ = fs::remove_dir_all(previous);
                } else {
                    let _ = fs::remove_file(previous);
                }
            }
            return Ok(());
        }
        let _ = child.kill();
        let _ = child.wait();
        Err(io::Error::other("startup failed"))
    }

    fn rollback(&self) -> io::Result<()> {
        let previous = self.0.dir.0.join("previous");
        // Files can be replaced directly, even when the failed image has
        // already disappeared. Only a non-empty app bundle must move aside.
        #[cfg(target_os = "macos")]
        if self.0.target.try_exists()? {
            previous.symlink_metadata()?;
            fs::rename(&self.0.target, &self.0.next)?;
            if let Err(error) = fs::rename(previous, &self.0.target) {
                let _ = fs::rename(&self.0.next, &self.0.target);
                return Err(error);
            }
            return Ok(());
        }
        fs::rename(previous, &self.0.target)
    }

    pub fn restart(self, hidden: bool) {
        if self.launch(hidden).is_err() && self.rollback().is_ok() {
            let _ = Command::new(&self.0.exe).arg(flag(false, hidden)).spawn();
        }
    }
}

pub fn acknowledge() {
    let mut output = io::stdout().lock();
    let _ = writeln!(output, "READY v{}", env!("CARGO_PKG_VERSION"));
    let _ = output.flush();
    #[cfg(windows)]
    thread::spawn(|| {
        let mut name = String::new();
        if io::stdin().read_line(&mut name).is_ok() {
            let _ = cleanup(name.trim_end());
        }
    });
}

#[cfg(windows)]
fn cleanup(name: &str) -> Option<()> {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    let (pid, stamp) = name.strip_prefix(".meowfollow-")?.split_once('-')?;
    if pid.len() != 8
        || stamp.len() != 32
        || !pid
            .bytes()
            .chain(stamp.bytes())
            .all(|c| c.is_ascii_hexdigit())
    {
        return None;
    }
    let dir = std::env::current_exe().ok()?.parent()?.join(name);
    let previous = dir.join("previous");
    for _ in 0..100 {
        let meta = dir.symlink_metadata().ok()?;
        if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return None;
        }
        if fs::remove_file(&previous).is_ok() {
            return fs::remove_dir(dir).ok();
        }
        thread::sleep(Duration::from_millis(100));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_rollback_never_discards_the_only_remaining_image() {
        let root = Scratch::create(&std::env::temp_dir()).unwrap();
        let exe = root.0.join("app");
        fs::write(&exe, b"new").unwrap();
        let dir = Scratch::create(&root.0).unwrap();
        let handoff = Handoff(Prepared {
            next: dir.0.join("next"),
            dir,
            exe: exe.clone(),
            target: exe.clone(),
            tag: "v1.2.3".into(),
        });
        assert!(handoff.rollback().is_err());
        drop(handoff);
        assert_eq!(fs::read(exe).unwrap(), b"new");
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
    }

    #[test]
    fn broken_archive_leaves_no_staging_files() {
        let root = Scratch::create(&std::env::temp_dir()).unwrap();
        #[cfg(target_os = "macos")]
        let exe = root.0.join("MeowFollow.app/Contents/MacOS/MeowFollow");
        #[cfg(not(target_os = "macos"))]
        let exe = root.0.join("MeowFollow");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, b"old").unwrap();
        assert!(prepare(&exe, b"broken", "v1.2.3".into()).is_err());
        assert_eq!(fs::read(exe).unwrap(), b"old");
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
    }

    #[test]
    fn swap_and_rollback_leave_original_settings_unchanged() {
        let root = Scratch::create(&std::env::temp_dir()).unwrap();
        let exe = root.0.join("我的猫 custom.exe");
        let ini = root.0.join("MeowFollow.ini");
        let data = b"[cat]\r\ncoat=8\r\nsound=0\r\nupdatecheck=0\r\nother=123\r\n";
        fs::write(&ini, data).unwrap();
        fs::write(&exe, b"old").unwrap();
        for (missing, disappeared) in [(true, false), (false, false), (false, true)] {
            let dir = Scratch::create(&root.0).unwrap();
            let next = dir.0.join("next");
            if !missing {
                fs::write(&next, b"new").unwrap();
            }
            let install = Prepared {
                dir,
                exe: exe.clone(),
                target: exe.clone(),
                next,
                tag: "v1.2.3".into(),
            };
            let result = install.activate();
            if missing {
                assert!(result.is_err());
            } else {
                let handoff = result.unwrap();
                assert_eq!(fs::read(&exe).unwrap(), b"new");
                assert_eq!(fs::read(&ini).unwrap(), data);
                if disappeared {
                    // The new image vanished before the child could start.
                    fs::remove_file(&exe).unwrap();
                }
                handoff.rollback().unwrap();
            }
            assert_eq!(fs::read(&exe).unwrap(), b"old");
            assert_eq!(fs::read(&ini).unwrap(), data);
            assert_eq!(fs::read_dir(&root.0).unwrap().count(), 2);
        }
    }
}
