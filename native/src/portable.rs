use std::path::{Path, PathBuf};

#[cfg(feature = "portable")]
use std::fs;
#[cfg(feature = "portable")]
use std::io::{Read, Seek, SeekFrom};
#[cfg(feature = "portable")]
use std::sync::OnceLock;

#[cfg(feature = "portable")]
use crate::model::APP_VERSION;

#[cfg(feature = "portable")]
static TOOLS_DIR: OnceLock<PathBuf> = OnceLock::new();

#[cfg(feature = "portable")]
include!(concat!(env!("OUT_DIR"), "/portable_assets.rs"));

#[cfg(feature = "portable")]
const BUNDLE_MAGIC: &[u8; 8] = b"BDBUNDL1";

#[cfg(feature = "portable")]
const BUNDLE_TRAILER_LEN: u64 = 16;

#[cfg(not(feature = "portable"))]
pub fn prepare_data() -> Result<(), String> {
    Ok(())
}

#[cfg(not(feature = "portable"))]
pub fn extract_tools() -> Result<(), String> {
    Ok(())
}

#[cfg(not(feature = "portable"))]
pub fn requires_extraction() -> bool {
    false
}

#[cfg(feature = "portable")]
pub fn requires_extraction() -> bool {
    !tools_ready_at(&runtime_tools_dir())
}

#[cfg(feature = "portable")]
pub fn prepare_data() -> Result<(), String> {
    let data_dir = data_dir().ok_or_else(|| "无法确定本地数据目录".to_string())?;
    fs::create_dir_all(&data_dir)
        .map_err(|error| format!("无法创建数据目录 {}：{error}", data_dir.display()))?;
    if let Some(old_dir) = legacy_data_dir() {
        if old_dir != data_dir && old_dir.is_dir() {
            for name in ["BBDown.data", "download_history.json", "native_queue.json"] {
                let source = old_dir.join(name);
                let destination = data_dir.join(name);
                if source.is_file() && !destination.exists() {
                    let _ = fs::copy(&source, &destination);
                }
            }
        }
    }
    // 先记录运行目录，即使工具已经解压完毕、无需再次启动后台解压，
    // 后续调用 tools_dir() 也能正确找到便携工具。
    let _ = TOOLS_DIR.set(runtime_tools_dir());
    Ok(())
}

#[cfg(feature = "portable")]
fn runtime_tools_dir() -> PathBuf {
    std::env::temp_dir()
        .join("AnMokkk_Studio")
        .join("BiliDownloader")
        .join("portable")
        .join(APP_VERSION)
}

#[cfg(feature = "portable")]
fn tools_ready_at(tools_dir: &Path) -> bool {
    let marker = tools_dir.join(".runtime-ready");
    marker.is_file()
        && EMBEDDED.iter().all(|file| {
            fs::metadata(tools_dir.join(file.name))
                .map(|meta| meta.len() == file.size)
                .unwrap_or(false)
        })
}

#[cfg(feature = "portable")]
pub fn extract_tools() -> Result<(), String> {
    let tools_dir = runtime_tools_dir();
    fs::create_dir_all(&tools_dir)
        .map_err(|error| format!("无法创建临时运行目录 {}：{error}", tools_dir.display()))?;
    if !tools_ready_at(&tools_dir) {
        extract_from_bundle(&tools_dir)?;
    }
    Ok(())
}

#[cfg(feature = "portable")]
fn extract_from_bundle(tools_dir: &Path) -> Result<(), String> {
    let source_path =
        std::env::current_exe().map_err(|error| format!("无法定位便携版程序：{error}"))?;
    let mut bundle = fs::File::open(&source_path)
        .map_err(|error| format!("无法打开便携版资源 {}：{error}", source_path.display()))?;
    let bundle_len = bundle
        .metadata()
        .map_err(|error| format!("无法读取便携版资源信息：{error}"))?
        .len();
    if bundle_len < BUNDLE_TRAILER_LEN {
        return Err("便携版内嵌资源缺失，请使用 native/build.ps1 重新构建".into());
    }
    bundle
        .seek(SeekFrom::End(-(BUNDLE_TRAILER_LEN as i64)))
        .map_err(|error| format!("无法定位便携版资源清单：{error}"))?;
    let mut trailer = [0u8; BUNDLE_TRAILER_LEN as usize];
    bundle
        .read_exact(&mut trailer)
        .map_err(|error| format!("无法读取便携版资源清单：{error}"))?;
    if &trailer[..8] != BUNDLE_MAGIC {
        return Err("便携版内嵌资源缺失或损坏，请使用 native/build.ps1 重新构建".into());
    }
    let total_size = u64::from_le_bytes(
        trailer[8..16]
            .try_into()
            .map_err(|_| "便携版资源清单格式错误".to_string())?,
    );
    let expected_total: u64 = EMBEDDED.iter().map(|file| file.size).sum();
    if total_size != expected_total || bundle_len < BUNDLE_TRAILER_LEN + total_size {
        return Err("便携版内嵌资源校验失败，请使用 native/build.ps1 重新构建".into());
    }

    let mut offset = bundle_len - BUNDLE_TRAILER_LEN - total_size;
    for file in EMBEDDED {
        let destination = tools_dir.join(file.name);
        let temporary = tools_dir.join(format!("{}.tmp", file.name));
        bundle
            .seek(SeekFrom::Start(offset))
            .map_err(|error| format!("无法读取便携版组件 {}：{error}", file.name))?;
        let mut source = (&mut bundle).take(file.size);
        let mut output = fs::File::create(&temporary)
            .map_err(|error| format!("无法释放便携版组件 {}：{error}", file.name))?;
        std::io::copy(&mut source, &mut output)
            .map_err(|error| format!("无法写入便携版组件 {}：{error}", file.name))?;
        drop(output);
        let extracted_size = fs::metadata(&temporary)
            .map(|meta| meta.len())
            .unwrap_or_default();
        if extracted_size != file.size {
            let _ = fs::remove_file(&temporary);
            return Err(format!("便携版组件校验失败：{}", file.name));
        }
        if destination.exists() {
            let _ = fs::remove_file(&destination);
        }
        fs::rename(&temporary, &destination)
            .map_err(|error| format!("无法安装便携版组件 {}：{error}", file.name))?;
        offset += file.size;
    }
    fs::write(tools_dir.join(".runtime-ready"), format!("{APP_VERSION}\n"))
        .map_err(|error| format!("无法写入运行标记：{error}"))?;
    Ok(())
}

#[cfg(feature = "portable")]
pub fn data_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(|base| {
            PathBuf::from(base)
                .join("AnMokkk_Studio")
                .join("BiliDownloader")
        })
}

#[cfg(not(feature = "portable"))]
pub fn data_dir() -> Option<PathBuf> {
    None
}

#[cfg(feature = "portable")]
pub fn legacy_data_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(|base| PathBuf::from(base).join("BiliDownloader"))
}

#[cfg(not(feature = "portable"))]
pub fn legacy_data_dir() -> Option<PathBuf> {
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
