use std::collections::VecDeque;
use std::fs;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::SystemTime;

use crate::model::{
    Config, QueueItem, QueueStatus, TaskResult, build_args, collect_outputs, parse_progress,
};
use crate::util::{decode_bytes, ensure_temp_dir, mask_secrets, open_dir};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone)]
pub struct ProcessControl {
    pub stopped: Arc<AtomicBool>,
    pub pid: Arc<AtomicU32>,
}

impl ProcessControl {
    pub fn new() -> Self {
        Self {
            stopped: Arc::new(AtomicBool::new(false)),
            pid: Arc::new(AtomicU32::new(0)),
        }
    }

    /// 用户点击停止：先标记，再用 taskkill 结束 BBDown 及其拉起的 aria2/ffmpeg 子进程树。
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        let pid = self.pid.load(Ordering::SeqCst);
        if pid != 0 {
            let _ = Command::new("taskkill.exe")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        }
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }
}

pub fn exe_path(home: &Path) -> PathBuf {
    crate::portable::tool_path(home, "BBDown.exe")
}

pub fn available(home: &Path) -> bool {
    exe_path(home).is_file()
}

fn pump_reader<R: Read + Send + 'static>(mut reader: R, tx: mpsc::Sender<String>) {
    thread::spawn(move || {
        let mut pending: Vec<u8> = Vec::new();
        let mut buffer = [0u8; 4096];
        loop {
            let count = match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => count,
                Err(_) => break,
            };
            for &byte in &buffer[..count] {
                if byte == b'\n' || byte == b'\r' {
                    if !pending.is_empty() {
                        let line = decode_bytes(&pending).trim().to_string();
                        pending.clear();
                        if !line.is_empty() {
                            let _ = tx.send(line);
                        }
                    }
                } else {
                    pending.push(byte);
                }
            }
        }
        if !pending.is_empty() {
            let line = decode_bytes(&pending).trim().to_string();
            if !line.is_empty() {
                let _ = tx.send(line);
            }
        }
    });
}

fn describe_failure(lines: &[String], return_code: Option<i32>) -> String {
    let joined = lines.join("\n");
    if joined.contains("UnauthorizedAccess") || joined.contains("IODenied") {
        return "下载失败：临时目录不可写，请检查 TEMP/TMP 环境变量".into();
    }
    if joined.contains("net_http") || joined.contains("ssl_connection") {
        return "下载失败：无法与 B 站建立 HTTPS 连接，请检查网络或代理".into();
    }
    if let Some(line) = lines.iter().rev().find(|line| !line.trim().is_empty()) {
        return format!("下载失败：{}", line.trim());
    }
    match return_code {
        Some(0) | None => "下载未产生任何输出，请检查网络连接".into(),
        Some(code) => format!("下载失败（BBDown 退出码 {code}），请检查网络连接"),
    }
}

fn is_audio(path: &Path) -> bool {
    const AUDIO_EXTENSIONS: &[&str] = &[
        ".m4a", ".aac", ".flac", ".wav", ".ogg", ".opus", ".wma", ".eac3", ".ac3", ".mp3",
    ];
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    AUDIO_EXTENSIONS.iter().any(|ext| name.ends_with(ext))
}

fn audio_files(root: &Path, started_at: chrono::DateTime<chrono::Local>) -> Vec<PathBuf> {
    fn visit(
        dir: &Path,
        depth: usize,
        started_at: chrono::DateTime<chrono::Local>,
        out: &mut Vec<(SystemTime, PathBuf)>,
    ) {
        if depth > 6 {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                visit(&path, depth + 1, started_at, out);
            } else if is_audio(&path) {
                let Ok(meta) = fs::metadata(&path) else {
                    continue;
                };
                if meta.len() < 64 * 1024 {
                    continue;
                }
                let Ok(modified) = meta.modified() else {
                    continue;
                };
                let dt = chrono::DateTime::<chrono::Local>::from(modified);
                if dt >= started_at - chrono::Duration::seconds(10) {
                    out.push((modified, path));
                }
            }
        }
    }
    let mut found = Vec::new();
    visit(root, 0, started_at, &mut found);
    found.sort_by_key(|(time, _)| *time);
    found.into_iter().map(|(_, path)| path).collect()
}

fn convert_audio_files(
    home: &Path,
    cfg: &Config,
    started_at: chrono::DateTime<chrono::Local>,
    on_log: &impl Fn(String),
) -> (bool, bool) {
    let root = cfg.work_dir(home);
    let files = audio_files(&root, started_at);
    if files.is_empty() {
        return (true, false);
    }
    let ffmpeg = cfg.ffmpeg_path(home);
    if !ffmpeg.is_file() {
        on_log("MP3 转换失败：未找到 ffmpeg.exe".into());
        return (false, true);
    }
    let mut success = true;
    let mut attempted = false;
    for source in files {
        if source
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mp3"))
        {
            continue;
        }
        attempted = true;
        let destination = source.with_extension("mp3");
        on_log(format!(
            "转换 MP3: {}",
            source
                .file_name()
                .map(|n| n.to_string_lossy())
                .unwrap_or_default()
        ));
        let output = Command::new(&ffmpeg)
            .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
            .arg(&source)
            .args(["-vn", "-codec:a", "libmp3lame", "-q:a", "2"])
            .arg(&destination)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        match output {
            Ok(output) if output.status.success() && destination.is_file() => {
                let _ = fs::remove_file(&source);
            }
            Ok(output) => {
                let detail = format!(
                    "{}{}",
                    decode_bytes(&output.stdout),
                    decode_bytes(&output.stderr)
                );
                let detail = detail.trim();
                let detail: String = detail.chars().take(300).collect();
                on_log(format!("MP3 转换失败: {detail}"));
                success = false;
            }
            Err(err) => {
                on_log(format!("MP3 转换异常: {err}"));
                success = false;
            }
        }
    }
    (success, attempted)
}

/// 下载一条队列任务。BBDown 的 stdout/stderr 在独立线程中读取并逐行回调，
/// 调用方负责把回调内容转发到 GPUI 的事件通道。
pub fn run_task(
    home: &Path,
    cfg: &Config,
    item: &QueueItem,
    control: &ProcessControl,
    on_log: &impl Fn(String),
    on_progress: &impl Fn(u8),
) -> TaskResult {
    if !available(home) {
        return TaskResult::failed("未找到 BBDown.exe，请确认程序目录完整");
    }
    let work_dir = cfg.work_dir(home);
    let _ = fs::create_dir_all(&work_dir);
    let temp_dir = ensure_temp_dir(home);
    let args = build_args(cfg, item, home);
    let started_at = chrono::Local::now();

    let mut command = Command::new(exe_path(home));
    if let Some(tools_dir) = crate::portable::tools_dir() {
        let mut paths = vec![tools_dir.clone()];
        if let Some(existing) = std::env::var_os("PATH") {
            paths.extend(std::env::split_paths(&existing));
        }
        if let Ok(joined) = std::env::join_paths(paths) {
            command.env("PATH", joined);
        }
        let ca_bundle = tools_dir.join("curl-ca-bundle.crt");
        if ca_bundle.is_file() {
            command.env("CURL_CA_BUNDLE", ca_bundle);
        }
    }
    command
        .args(&args)
        .current_dir(home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("TEMP", &temp_dir)
        .env("TMP", &temp_dir)
        .env("DOTNET_CLI_UI_LANGUAGE", "zh-Hans")
        .creation_flags(CREATE_NO_WINDOW);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => return TaskResult::failed(format!("启动 BBDown 失败：{err}")),
    };
    control.pid.store(child.id(), Ordering::SeqCst);

    let (line_tx, line_rx) = mpsc::channel::<String>();
    if let Some(stdout) = child.stdout.take() {
        let tx = line_tx.clone();
        pump_reader(stdout, tx);
    }
    if let Some(stderr) = child.stderr.take() {
        let tx = line_tx.clone();
        pump_reader(stderr, tx);
    }
    drop(line_tx);

    let mut lines: VecDeque<String> = VecDeque::new();
    let mut last_progress: Option<u8> = None;
    for raw_line in line_rx {
        let line = mask_secrets(&raw_line);
        if let Some(percent) = parse_progress(&raw_line) {
            if last_progress != Some(percent) {
                last_progress = Some(percent);
                on_progress(percent);
            }
        }
        on_log(line.clone());
        lines.push_back(line);
        while lines.len() > 400 {
            lines.pop_front();
        }
    }
    let status = child.wait();
    control.pid.store(0, Ordering::SeqCst);

    if control.is_stopped() {
        return TaskResult {
            status: QueueStatus::Stopped,
            message: "已停止下载".into(),
            output_file: String::new(),
            output_dir: String::new(),
        };
    }
    let Ok(status) = status else {
        return TaskResult::failed("等待 BBDown 退出失败");
    };
    if !status.success() {
        return TaskResult::failed(describe_failure(
            &lines.iter().cloned().collect::<Vec<_>>(),
            status.code(),
        ));
    }

    on_progress(100);
    let mut message = "下载完成".to_string();
    if item.audio_mp3 {
        let (ok, attempted) = convert_audio_files(home, cfg, started_at, on_log);
        if !ok {
            message = "下载完成，但 MP3 转换失败（请检查 ffmpeg）".into();
        } else if attempted {
            message = "下载完成 · MP3 转换完成".into();
        } else {
            message = "下载完成 · 未发现需要转换的新音频".into();
        }
    }
    let (output_file, output_dir) = collect_outputs(cfg, home, started_at);
    if item.open_folder && !output_dir.is_empty() {
        let _ = open_dir(Path::new(&output_dir));
    }
    TaskResult {
        status: QueueStatus::Success,
        message,
        output_file,
        output_dir,
    }
}

pub fn extract_title(line: &str) -> Option<String> {
    for marker in ["视频标题:", "视频标题：", "标题:", "标题："] {
        if let Some((_, rest)) = line.split_once(marker) {
            let title = rest.trim().trim_matches('"').trim();
            if !title.is_empty() {
                return Some(title.chars().take(100).collect());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_description_prefers_known_env_errors() {
        let lines = vec!["System.UnauthorizedAccessException".to_string()];
        assert!(describe_failure(&lines, Some(1)).contains("临时目录不可写"));
        let lines = vec!["net_http_ssl_connection_failed".to_string()];
        assert!(describe_failure(&lines, Some(1)).contains("HTTPS"));
        let lines = vec!["第一行".to_string(), "最后一行".to_string()];
        assert_eq!(describe_failure(&lines, Some(9)), "下载失败：最后一行");
    }

    #[test]
    fn title_is_extracted_from_bbdown_output() {
        assert_eq!(
            extract_title("视频标题: 测试视频"),
            Some("测试视频".to_string())
        );
        assert_eq!(extract_title("[进度] 10%"), None);
    }

    #[test]
    fn process_control_starts_unstopped() {
        let control = ProcessControl::new();
        assert!(!control.is_stopped());
        assert_eq!(control.pid.load(Ordering::SeqCst), 0);
    }
}
