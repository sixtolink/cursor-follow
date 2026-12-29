//! mac/Linux 的 `[cat]` 节整数 ini 读写（§3.7）。Windows 继续用 GetPrivateProfileStringW 保证落盘格式与现状逐字节一致；
//! 三处都是 `key=value` 整数、LF 或 CRLF 均可读，文件可以互相拷贝。写入走临时文件 + rename。
use std::fs;
use std::path::{Path, PathBuf};

const SECTION: &str = "[cat]";

pub struct Ini {
    path: PathBuf,
}

impl Ini {
    pub fn new(path: PathBuf) -> Self { Self { path } }

    pub fn path(&self) -> &Path { &self.path }

    fn lines(&self) -> std::io::Result<Vec<String>> {
        match fs::read_to_string(&self.path) {
            Ok(text) => Ok(text.lines().map(str::to_owned).collect()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }

    fn split(line: &str) -> Option<(&str, &str)> {
        let (key, value) = line.trim().split_once('=')?;
        Some((key.trim(), value.trim()))
    }

    pub fn get(&self, key: &str, default: i32) -> std::io::Result<i32> {
        let mut inside = false;
        for line in self.lines()? {
            let line = line.trim();
            if line.starts_with('[') { inside = line.eq_ignore_ascii_case(SECTION); continue; }
            if !inside { continue; }
            if let Some((k, v)) = Self::split(&line) {
                if k == key { return Ok(v.parse().unwrap_or(default)); }
            }
        }
        Ok(default)
    }

    /// 替换 `[cat]` 节里的键；节或键不存在就在节末尾（或文件末尾新建节）追加。
    pub fn set(&mut self, key: &str, value: i32) -> bool {
        let Ok(mut lines) = self.lines() else { return false };
        let entry = format!("{key}={value}");
        let mut inside = false;
        let mut insert_at = None;
        for (i, line) in lines.iter_mut().enumerate() {
            let trimmed = line.trim().to_owned();
            if trimmed.starts_with('[') {
                if inside && insert_at.is_none() { insert_at = Some(i); }
                inside = trimmed.eq_ignore_ascii_case(SECTION);
                if inside { insert_at = Some(i + 1); }
                continue;
            }
            if !inside { continue; }
            if let Some((k, _)) = Self::split(&trimmed) {
                if k == key { *line = entry.clone(); return self.write(lines); }
                insert_at = Some(i + 1);
            }
        }
        let at = insert_at.unwrap_or_else(|| {
            lines.push(SECTION.to_owned());
            lines.len()
        });
        lines.insert(at, entry);
        self.write(lines)
    }

    fn write(&self, lines: Vec<String>) -> bool {
        let mut text = lines.join("\n");
        text.push('\n');
        let tmp = self.path.with_extension("ini.tmp");
        if fs::write(&tmp, text).is_err() { return false; }
        fs::rename(&tmp, &self.path).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> Ini {
        let mut path = std::env::temp_dir();
        path.push(format!("meowfollow-ini-test-{}-{name}.ini", std::process::id()));
        let _ = fs::remove_file(&path);
        Ini::new(path)
    }

    #[test]
    fn unreadable_settings_are_not_treated_as_an_empty_file() {
        let mut ini = scratch("unreadable");
        let bad = b"[cat]\ncoat=12\n\xff\n";
        fs::write(ini.path(), bad).unwrap();
        assert!(ini.get("coat", 0).is_err());
        assert!(!ini.set("coat", 0));
        assert_eq!(fs::read(ini.path()).unwrap(), bad);
        fs::remove_file(ini.path()).unwrap();
    }

    #[test]
    fn reads_missing_keys_as_default_and_round_trips_integers() {
        let mut ini = scratch("roundtrip");
        assert_eq!(ini.get("size", 96).unwrap(), 96);
        assert!(ini.set("size", 128));
        assert!(ini.set("speed", 2));
        assert_eq!(ini.get("size", 96).unwrap(), 128);
        assert_eq!(ini.get("speed", 1).unwrap(), 2);
        assert!(ini.set("size", 64));
        assert_eq!(ini.get("size", 96).unwrap(), 64);
        assert_eq!(ini.get("speed", 1).unwrap(), 2);
        let text = fs::read_to_string(ini.path()).unwrap();
        assert!(text.starts_with("[cat]\nsize=64\nspeed=2\n"), "{text}");
        let _ = fs::remove_file(ini.path());
    }

    #[test]
    fn reads_windows_style_files_and_keeps_other_sections() {
        let mut ini = scratch("crlf");
        fs::write(ini.path(), "[other]\r\nx=1\r\n[cat]\r\nvolume = 70\r\nlang=2\r\n[more]\r\ny=2\r\n").unwrap();
        assert_eq!(ini.get("volume", 40).unwrap(), 70);
        assert_eq!(ini.get("lang", 0).unwrap(), 2);
        assert_eq!(ini.get("x", 0).unwrap(), 0);
        assert!(ini.set("sound", 0));
        let text = fs::read_to_string(ini.path()).unwrap();
        // 读取接受 CRLF；写回统一为 LF（Windows 的 GetPrivateProfileStringW 两种都能读）。
        assert_eq!(text, "[other]\nx=1\n[cat]\nvolume = 70\nlang=2\nsound=0\n[more]\ny=2\n");
        assert_eq!(ini.get("sound", 1).unwrap(), 0);
        let _ = fs::remove_file(ini.path());
    }
}
