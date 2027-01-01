use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

pub fn decode_bytes(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    let (text, _, _) = encoding_rs::GBK.decode(bytes);
    text.into_owned()
}

pub fn mask_secrets(text: &str) -> String {
    static SECRET_RE: OnceLock<Regex> = OnceLock::new();
    let re = SECRET_RE.get_or_init(|| {
        Regex::new(
            r#"(?i)(SESSDATA|bili_jct|DedeUserID__ckMd5|access_token|refresh_token)=([^;\s'\"]+)"#,
        )
        .expect("secret regex")
    });
    re.replace_all(text, |caps: &regex::Captures<'_>| {
        let value = caps.get(2).map(|m| m.as_str()).unwrap_or("");
        let head: String = value.chars().take(4).collect();
        format!(
            "{}={head}***",
            caps.get(1).map(|m| m.as_str()).unwrap_or("")
        )
    })
    .into_owned()
}

pub fn now_string() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

pub fn trim_text(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let head: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{head}…")
}

pub fn unique_destination(folder: &Path, name: &std::ffi::OsStr) -> PathBuf {
    let target = folder.join(name);
    if !target.exists() {
        return target;
    }
    let raw = name.to_string_lossy();
    let path = Path::new(raw.as_ref());
    let (stem, ext): (String, String) = if target.is_dir() {
        (raw.to_string(), String::new())
    } else {
        (
            path.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| raw.to_string()),
            path.extension()
                .map(|s| format!(".{}", s.to_string_lossy()))
                .unwrap_or_default(),
        )
    };
    for index in 2_u64.. {
        let candidate = folder.join(format!("{stem} ({index}){ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    unreachable!()
}

pub fn system_uses_dark() -> bool {
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Ok(key) =
            hkcu.open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize")
        {
            if let Ok(light) = key.get_value::<u32, _>("AppsUseLightTheme") {
                return light == 0;
            }
        }
    }
    true
}

/// Windows 在 `HKCU\Software\Microsoft\Windows\DWM\AccentColor` 中以 ABGR 顺序保存
/// 强调色（0xAABBGGRR），这里返回对应的 RGB。
pub fn decode_accent_dword(value: u32) -> (u8, u8, u8) {
    (
        (value & 0xFF) as u8,
        ((value >> 8) & 0xFF) as u8,
        ((value >> 16) & 0xFF) as u8,
    )
}

pub fn system_accent_rgb() -> Option<(u8, u8, u8)> {
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let key = hkcu.open_subkey("Software\\Microsoft\\Windows\\DWM").ok()?;
        let value: u32 = key.get_value("AccentColor").ok()?;
        if value == 0 {
            None
        } else {
            Some(decode_accent_dword(value))
        }
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn open_dir(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("目录不存在：{}", path.display()));
    }
    Command::new("explorer.exe")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开目录失败：{e}"))
}

pub fn reveal_path(path: &Path) -> Result<(), String> {
    if path.is_file() {
        Command::new("explorer.exe")
            .arg(format!("/select,{}", path.display()))
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("定位文件失败：{e}"))
    } else {
        open_dir(path)
    }
}

pub fn open_url(url: &str) -> Result<(), String> {
    let url = url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("只允许打开 http/https 链接".into());
    }
    Command::new("rundll32.exe")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开链接失败：{e}"))
}

pub fn read_clipboard() -> String {
    arboard::Clipboard::new()
        .and_then(|mut clipboard| clipboard.get_text())
        .unwrap_or_default()
}

pub fn ensure_temp_dir(home: &Path) -> PathBuf {
    let mut candidates = vec![home.join(".bbdown-tmp")];
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local).join("BiliDownloader").join("tmp"));
    }
    candidates.push(std::env::temp_dir());
    for path in candidates {
        if fs::create_dir_all(&path).is_err() {
            continue;
        }
        let probe = path.join(".write-probe");
        if fs::write(&probe, b"x").is_err() {
            continue;
        }
        let _ = fs::remove_file(&probe);
        let _ = fs::create_dir_all(path.join("system-commandline-sentinel-files"));
        return path;
    }
    home.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_masked_for_logs() {
        let text = "cookie SESSDATA=123456789; bili_jct=abcdef; access_token=secret";
        let masked = mask_secrets(text);
        assert!(!masked.contains("123456789"));
        assert!(!masked.contains("abcdef"));
        assert!(!masked.contains("secret"));
        assert!(masked.contains("SESSDATA=1234***"));
    }

    #[test]
    fn trims_by_characters_not_bytes() {
        assert_eq!(trim_text("哔哩哔哩下载器", 4), "哔哩哔…");
        assert_eq!(trim_text("abc", 10), "abc");
    }

    #[test]
    fn windows_accent_is_decoded_from_abgr() {
        assert_eq!(decode_accent_dword(0xFF6ACC00), (0, 204, 106));
    }
}
