use std::path::{Path, PathBuf};

#[cfg(feature = "portable")]
use std::fs;
#[cfg(feature = "portable")]
use std::sync::OnceLock;

#[cfg(feature = "portable")]
use crate::model::APP_VERSION;

#[cfg(feature = "portable")]
static TOOLS_DIR: OnceLock<PathBuf> = OnceLock::new();

#[cfg(feature = "portable")]
struct EmbeddedFile {
    name: &'static str,
    bytes: &'static [u8],
}

#[cfg(feature = "portable")]
const EMBEDDED: &[EmbeddedFile] = &[
    EmbeddedFile {
        name: "BBDown.exe",
        bytes: include_bytes!("../../BBDown.exe"),
    },
    EmbeddedFile {
        name: "ffmpeg.exe",
        bytes: include_bytes!("../../ffmpeg.exe"),
    },
    EmbeddedFile {
        name: "aria2c.exe",
        bytes: include_bytes!("../../aria2c.exe"),
    },
    EmbeddedFile {
        name: "curl.exe",
        bytes: include_bytes!("../../curl.exe"),
    },
    EmbeddedFile {
        name: "curl-ca-bundle.crt",
        bytes: include_bytes!("../../curl-ca-bundle.crt"),
    },
    EmbeddedFile {
        name: "libcurl-x64.dll",
        bytes: include_bytes!("../../libcurl-x64.dll"),
    },
    EmbeddedFile {
        name: "avcodec-61.dll",
        bytes: include_bytes!("../../avcodec-61.dll"),
    },
    EmbeddedFile {
        name: "avdevice-61.dll",
        bytes: include_bytes!("../../avdevice-61.dll"),
    },
    EmbeddedFile {
        name: "avfilter-10.dll",
        bytes: include_bytes!("../../avfilter-10.dll"),
    },
    EmbeddedFile {
        name: "avformat-61.dll",
        bytes: include_bytes!("../../avformat-61.dll"),
    },
    EmbeddedFile {
        name: "avutil-59.dll",
        bytes: include_bytes!("../../avutil-59.dll"),
    },
    EmbeddedFile {
        name: "postproc-58.dll",
        bytes: include_bytes!("../../postproc-58.dll"),
    },
    EmbeddedFile {
        name: "swresample-5.dll",
        bytes: include_bytes!("../../swresample-5.dll"),
    },
    EmbeddedFile {
        name: "swscale-8.dll",
        bytes: include_bytes!("../../swscale-8.dll"),
    },
];

#[cfg(not(feature = "portable"))]
pub fn prepare() -> Result<(), String> {
    Ok(())
}

#[cfg(feature = "portable")]
pub fn prepare() -> Result<(), String> {
    let data_dir = data_dir().ok_or_else(|| "无法确定本地数据目录".to_string())?;
    fs::create_dir_all(&data_dir)
        .map_err(|error| format!("无法创建数据目录 {}：{error}", data_dir.display()))?;

    let tools_dir = std::env::temp_dir()
        .join("BiliDownloader")
        .join("portable")
        .join(APP_VERSION);
    fs::create_dir_all(&tools_dir)
        .map_err(|error| format!("无法创建临时运行目录 {}：{error}", tools_dir.display()))?;

    let marker = tools_dir.join(".runtime-ready");
    let ready = marker.is_file()
        && EMBEDDED.iter().all(|file| {
            fs::metadata(tools_dir.join(file.name))
                .map(|meta| meta.len() == file.bytes.len() as u64)
                .unwrap_or(false)
        });

    if !ready {
        for file in EMBEDDED {
            let destination = tools_dir.join(file.name);
            let temporary = tools_dir.join(format!("{}.tmp", file.name));
            fs::write(&temporary, file.bytes)
                .map_err(|error| format!("无法释放便携版组件 {}：{error}", file.name))?;
            if destination.exists() {
                let _ = fs::remove_file(&destination);
            }
            fs::rename(&temporary, &destination)
                .map_err(|error| format!("无法安装便携版组件 {}：{error}", file.name))?;
            let size = fs::metadata(&destination)
                .map(|meta| meta.len())
                .unwrap_or_default();
            if size != file.bytes.len() as u64 {
                return Err(format!("便携版组件校验失败：{}", file.name));
            }
        }
        fs::write(&marker, format!("{APP_VERSION}\n"))
            .map_err(|error| format!("无法写入运行标记：{error}"))?;
    }

    TOOLS_DIR
        .set(tools_dir)
        .map_err(|_| "临时运行目录已经初始化".to_string())
}

#[cfg(feature = "portable")]
pub fn data_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(|base| PathBuf::from(base).join("BiliDownloader"))
}

#[cfg(not(feature = "portable"))]
pub fn data_dir() -> Option<PathBuf> {
    None
}

#[cfg(feature = "portable")]
pub fn tools_dir() -> Option<PathBuf> {
    TOOLS_DIR.get().cloned()
}

#[cfg(not(feature = "portable"))]
pub fn tools_dir() -> Option<PathBuf> {
    None
}

pub fn tool_path(home: &Path, name: &str) -> PathBuf {
    if let Some(dir) = tools_dir() {
        let bundled = dir.join(name);
        if bundled.is_file() {
            return bundled;
        }
    }
    home.join(name)
}

#[cfg(feature = "portable")]
pub fn default_download_dir() -> Option<PathBuf> {
    videos_dir().map(|dir| dir.join("BiliDownloaders"))
}

#[cfg(not(feature = "portable"))]
pub fn default_download_dir() -> Option<PathBuf> {
    None
}

#[cfg(feature = "portable")]
fn videos_dir() -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Videos, SHGetKnownFolderPath};

    unsafe {
        let mut raw: *mut u16 = std::ptr::null_mut();
        let result = SHGetKnownFolderPath(&FOLDERID_Videos, 0, std::ptr::null_mut(), &mut raw);
        if result >= 0 && !raw.is_null() {
            let len = (0..).take_while(|&index| *raw.add(index) != 0).count();
            let path = PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(raw, len)));
            CoTaskMemFree(raw.cast());
            if !path.as_os_str().is_empty() {
                return Some(path);
            }
        }
    }
    std::env::var_os("USERPROFILE").map(|base| PathBuf::from(base).join("Videos"))
}

pub fn show_fatal(message: &str) {
    let _ = rfd::MessageDialog::new()
        .set_title("BiliDownloader")
        .set_description(format!("便携版运行环境初始化失败：\n{message}"))
        .set_level(rfd::MessageLevel::Error)
        .show();
}
