use std::fs;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, SystemTime};

use crate::model::{
    Config, MediaMode, QueueItem, QueueStatus, TaskResult, build_args, collect_outputs,
    parse_progress,
};
use crate::util::{decode_bytes, ensure_temp_dir, mask_secrets, open_dir, unique_destination};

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
            Self::terminate_pid(pid);
        }
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    /// 登记新启动的子进程。若停止信号恰好落在启动与登记之间，立即补发结束命令，
    /// 避免子进程在点击停止后继续运行。
    fn attach_child(&self, pid: u32) {
        self.pid.store(pid, Ordering::SeqCst);
        if self.is_stopped() {
            Self::terminate_pid(pid);
        }
    }

    fn terminate_pid(pid: u32) {
        let _ = Command::new("taskkill.exe")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
}

pub fn exe_path(home: &Path) -> PathBuf {
    crate::portable::tool_path(home, "BBDown.exe")
}

pub fn available(home: &Path) -> bool {
    exe_path(home).is_file()
}

fn spawn_bbdown(
    home: &Path,
    args: &[String],
    temp_dir: &Path,
) -> std::io::Result<std::process::Child> {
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
        .args(args)
        .current_dir(home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("TEMP", temp_dir)
        .env("TMP", temp_dir)
        .env("DOTNET_CLI_UI_LANGUAGE", "zh-Hans")
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
}

fn is_retryable_failure(lines: &[String]) -> bool {
    let joined = lines.join("\n").to_ascii_lowercase();
    [
        "net_http",
        "ssl_connection",
        "timed out",
        "超时",
        "403",
        "502",
        "503",
        "下载出现异常",
        "connection reset",
    ]
    .iter()
    .any(|needle| joined.contains(needle))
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
    if joined.contains("ssl_connection") || joined.to_ascii_lowercase().contains("timed out") {
        return "下载失败：无法与 B 站建立 HTTPS 连接，请检查网络或代理".into();
    }
    if joined.contains("net_http_message_not_success") || joined.contains("403") {
        return "下载失败：B 站 CDN 返回 HTTP 错误（403 Forbidden），多次重试后仍失败，请稍后再试"
            .into();
    }
    if joined.contains("net_http") {
        return "下载失败：B 站接口返回 HTTP 错误，请稍后再试".into();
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
                if meta.len() == 0 {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AudioConversion {
    Converted,
    AlreadyMp3,
    MissingAudio,
    Failed,
    Stopped,
}

fn convert_audio_files(
    home: &Path,
    cfg: &Config,
    started_at: chrono::DateTime<chrono::Local>,
    control: &ProcessControl,
    on_log: &impl Fn(String),
) -> AudioConversion {
    if control.is_stopped() {
        return AudioConversion::Stopped;
    }
    let root = cfg.work_dir(home);
    let mut files = audio_files(&root, started_at);
    if files.is_empty() {
        return AudioConversion::MissingAudio;
    }
    files.retain(|path| {
        !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mp3"))
    });
    if files.is_empty() {
        return AudioConversion::AlreadyMp3;
    }
    let ffmpeg = cfg.ffmpeg_path(home);
    if !ffmpeg.is_file() {
        on_log("MP3 转换失败：未找到 ffmpeg.exe".into());
        return AudioConversion::Failed;
    }
    let mut success = true;
    for source in files {
        if control.is_stopped() {
            return AudioConversion::Stopped;
        }
        let requested = source.with_extension("mp3");
        let destination =
            unique_destination(requested.parent().unwrap(), requested.file_name().unwrap());
        on_log(format!(
            "转换 MP3: {}",
            source
                .file_name()
                .map(|n| n.to_string_lossy())
                .unwrap_or_default()
        ));
        let child = Command::new(&ffmpeg)
            .args(["-n", "-hide_banner", "-loglevel", "error", "-i"])
            .arg(&source)
            .args(["-vn", "-codec:a", "libmp3lame", "-q:a", "2"])
            .arg(&destination)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
        let child = match child {
            Ok(child) => child,
            Err(_) if control.is_stopped() => return AudioConversion::Stopped,
            Err(error) => {
                on_log(format!("MP3 转换异常: {error}"));
                success = false;
                continue;
            }
        };
        control.attach_child(child.id());
        let output = child.wait_with_output();
        control.pid.store(0, Ordering::SeqCst);
        if control.is_stopped() {
            let _ = fs::remove_file(&destination);
            return AudioConversion::Stopped;
        }
        let output = match output {
            Ok(output) => output,
            Err(error) => {
                let _ = fs::remove_file(&destination);
                on_log(format!("等待 MP3 转换进程失败: {error}"));
                success = false;
                continue;
            }
        };
        let destination_ready = output.status.success()
            && fs::metadata(&destination)
                .map(|meta| meta.len() > 0)
                .unwrap_or(false);
        if destination_ready {
            let _ = fs::remove_file(&source);
        } else {
            let _ = fs::remove_file(&destination);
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
    }
    if success {
        AudioConversion::Converted
    } else {
        AudioConversion::Failed
    }
}

fn finalize_successful_download(
    home: &Path,
    cfg: &Config,
    item: &QueueItem,
    control: &ProcessControl,
    started_at: chrono::DateTime<chrono::Local>,
    on_log: &impl Fn(String),
) -> TaskResult {
    let staging = cfg.work_dir(home);
    let mut message = "下载完成".to_string();
    let mut conversion_failure: Option<&'static str> = None;
    let mut original_audio_preserved = false;
    if item.media_mode(cfg) == MediaMode::Mp3 {
        match convert_audio_files(home, cfg, started_at, control, on_log) {
            AudioConversion::Converted => message = "下载完成 · MP3 转换完成".into(),
            AudioConversion::AlreadyMp3 => message = "下载完成 · 音频已是 MP3 格式".into(),
            AudioConversion::MissingAudio => {
                conversion_failure = Some("下载结束，但未找到可转换的音频文件");
            }
            AudioConversion::Failed => {
                conversion_failure = Some("下载完成，但部分或全部 MP3 转换失败（请检查 ffmpeg）");
                original_audio_preserved = true;
            }
            AudioConversion::Stopped => {
                let _ = fs::remove_dir_all(&staging);
                return TaskResult {
                    status: QueueStatus::Stopped,
                    message: "已停止下载（MP3 转换已中止）".into(),
                    output_file: String::new(),
                    output_dir: String::new(),
                };
            }
        }
    }

    let (output_file, output_dir) = match collect_outputs(cfg, home, started_at) {
        Ok(outputs) => outputs,
        Err(error) => {
            let message = conversion_failure
                .map(|reason| format!("{reason}；{error}"))
                .unwrap_or(error);
            return TaskResult {
                status: QueueStatus::Failed,
                message,
                output_file: String::new(),
                output_dir: String::new(),
            };
        }
    };
    if output_file.is_empty() {
        let reason = conversion_failure.unwrap_or("下载结束，但未找到可归集的媒体文件");
        return TaskResult {
            status: QueueStatus::Failed,
            message: format!(
                "{reason}；暂存内容保留在 {}，请检查下载日志",
                staging.display()
            ),
            output_file: String::new(),
            output_dir: String::new(),
        };
    }

    if let Err(error) = fs::remove_dir_all(&staging) {
        on_log(format!(
            "下载已完成，但清理暂存目录失败（{}）：{error}",
            staging.display()
        ));
    }
    if item.open_folder && !output_dir.is_empty() {
        let _ = open_dir(Path::new(&output_dir));
    }
    if let Some(reason) = conversion_failure {
        let detail = if original_audio_preserved {
            "未能转换的原始音频已保留"
        } else {
            "其他已识别的下载产物已归集"
        };
        return TaskResult {
            status: QueueStatus::Failed,
            message: format!("{reason}；{detail}在 {output_dir}"),
            output_file,
            output_dir,
        };
    }
    TaskResult {
        status: QueueStatus::Success,
        message,
        output_file,
        output_dir,
    }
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
    let started_at = chrono::Local::now();
    let final_output_dir = cfg.output_dir(home);
    let _ = fs::create_dir_all(&final_output_dir);
    let staging = home.join(".bbdown-work").join(format!(
        "{}-{}",
        item.id,
        started_at.format("%Y%m%d-%H%M%S")
    ));
    let _ = fs::remove_dir_all(&staging);
    if let Err(error) = fs::create_dir_all(&staging) {
        return TaskResult::failed(format!("无法创建下载临时目录：{error}"));
    }
    let temp_dir = ensure_temp_dir(home);
    let mut run_cfg = cfg.clone();
    run_cfg.work_dir = staging.to_string_lossy().into_owned();
    run_cfg.output_dir = final_output_dir.to_string_lossy().into_owned();
    // BBDown 不会自动读取数据目录里的 BBDown.data；必须显式传入应用验证过的 Cookie，
    // 否则已登录用户也可能被 BBDown 当作游客，只解析到 480P。
    let (cookie, _) = crate::bili::read_cookie(home, cfg);
    if !cookie.is_empty() {
        run_cfg.cookie = cookie;
    }
    // 未登录时 Web 接口通常只提供 480P；自动改用 TV 接口可拿到 720P。
    // 已登录用户保持原有 Web 接口，以免 TV 接口缺少网页登录态而降低可选清晰度。
    if !run_cfg.use_tv_api && !run_cfg.use_app_api && !run_cfg.use_intl_api {
        let account = crate::bili::check_login(home, cfg);
        if !account.logged_in {
            run_cfg.use_tv_api = true;
            on_log(
                "未检测到有效登录，已自动改用 TV 接口（最高 720P；登录后可下载 1080P 及以上）"
                    .into(),
            );
        }
    }
    let args = build_args(&run_cfg, item, home);

    const MAX_ATTEMPTS: usize = 3;
    let mut last_progress: Option<u8> = None;
    let mut attempt_lines: Vec<String> = Vec::new();
    let mut failure: Option<(Vec<String>, Option<i32>)> = None;

    for attempt in 1..=MAX_ATTEMPTS {
        if control.is_stopped() {
            let _ = fs::remove_dir_all(&staging);
            return TaskResult {
                status: QueueStatus::Stopped,
                message: "已停止下载".into(),
                output_file: String::new(),
                output_dir: String::new(),
            };
        }
        let mut child = match spawn_bbdown(home, &args, &temp_dir) {
            Ok(child) => child,
            Err(err) => {
                let _ = fs::remove_dir_all(&staging);
                return TaskResult::failed(format!("启动 BBDown 失败：{err}"));
            }
        };
        control.attach_child(child.id());

        let (line_tx, line_rx) = mpsc::channel::<String>();
        if let Some(stdout) = child.stdout.take() {
            pump_reader(stdout, line_tx.clone());
        }
        if let Some(stderr) = child.stderr.take() {
            pump_reader(stderr, line_tx.clone());
        }
        drop(line_tx);

        attempt_lines.clear();
        for raw_line in line_rx {
            let line = mask_secrets(&raw_line);
            if let Some(percent) = parse_progress(&raw_line) {
                if last_progress != Some(percent) {
                    last_progress = Some(percent);
                    on_progress(percent);
                }
            }
            on_log(line.clone());
            attempt_lines.push(line);
        }
        let status = child.wait();
        control.pid.store(0, Ordering::SeqCst);

        if control.is_stopped() {
            let _ = fs::remove_dir_all(&staging);
            return TaskResult {
                status: QueueStatus::Stopped,
                message: "已停止下载".into(),
                output_file: String::new(),
                output_dir: String::new(),
            };
        }
        let Ok(status) = status else {
            let _ = fs::remove_dir_all(&staging);
            return TaskResult::failed("等待 BBDown 退出失败");
        };
        if status.success() {
            break;
        }
        if is_retryable_failure(&attempt_lines) && attempt < MAX_ATTEMPTS {
            on_log(format!(
                "下载流被中断（第 {attempt}/{MAX_ATTEMPTS} 次尝试），3 秒后重新解析并自动重试…"
            ));
            on_progress(0);
            thread::sleep(Duration::from_secs(3));
            if control.is_stopped() {
                let _ = fs::remove_dir_all(&staging);
                return TaskResult {
                    status: QueueStatus::Stopped,
                    message: "已停止下载".into(),
                    output_file: String::new(),
                    output_dir: String::new(),
                };
            }
            continue;
        }
        failure = Some((attempt_lines.clone(), status.code()));
        break;
    }

    if let Some((lines, code)) = failure {
        let message = describe_failure(&lines, code);
        let _ = fs::remove_dir_all(&staging);
        return TaskResult::failed(message);
    }

    on_progress(100);
    finalize_successful_download(home, &run_cfg, item, control, started_at, on_log)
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
        let lines =
            vec!["net_http_message_not_success_statuscode_reason, 403, Forbidden".to_string()];
        assert!(describe_failure(&lines, Some(1)).contains("403"));
        assert!(is_retryable_failure(&lines));
        let lines = vec!["第一行".to_string(), "最后一行".to_string()];
        assert_eq!(describe_failure(&lines, Some(9)), "下载失败：最后一行");
        assert!(!is_retryable_failure(&lines));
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

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new(name: &str) -> Self {
            let nonce = SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join(".test-tmp")
                .join(format!("{name}-{}-{nonce}", std::process::id()));
            fs::create_dir_all(&root).unwrap();
            Self(root)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn staged_config(root: &TestDirectory) -> Config {
        let staging = root.0.join("staging");
        let output = root.0.join("output");
        fs::create_dir_all(&staging).unwrap();
        Config {
            work_dir: staging.to_string_lossy().into_owned(),
            output_dir: output.to_string_lossy().into_owned(),
            ffmpeg_path: root
                .0
                .join("missing-ffmpeg.exe")
                .to_string_lossy()
                .into_owned(),
            ..Config::default()
        }
    }

    #[test]
    fn existing_mp3_needs_no_encoder() {
        let root = TestDirectory::new("already-mp3");
        let cfg = staged_config(&root);
        fs::write(cfg.work_dir(&root.0).join("sound.MP3"), b"original").unwrap();
        assert_eq!(
            convert_audio_files(
                &root.0,
                &cfg,
                chrono::Local::now(),
                &ProcessControl::new(),
                &|_| {}
            ),
            AudioConversion::AlreadyMp3
        );
    }

    #[test]
    fn mp3_conversion_keeps_existing_track_with_same_stem() {
        let root = TestDirectory::new("mp3-collision");
        let mut cfg = staged_config(&root);
        let ffmpeg = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ffmpeg.exe");
        cfg.ffmpeg_path = ffmpeg.to_string_lossy().into_owned();
        let staging = cfg.work_dir(&root.0);
        fs::write(staging.join("音轨.mp3"), b"existing").unwrap();
        let status = Command::new(&ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", "anullsrc", "-t", "0.1"])
            .arg(staging.join("音轨.wav"))
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .unwrap();
        assert!(status.success());
        let mut item = QueueItem::new(1, "BV1test".into());
        item.audio_mp3 = true;
        let result = finalize_successful_download(
            &root.0,
            &cfg,
            &item,
            &ProcessControl::new(),
            chrono::Local::now(),
            &|_| {},
        );
        assert_eq!(result.status, QueueStatus::Success, "{}", result.message);
        let output = cfg.output_dir(&root.0);
        assert_eq!(fs::metadata(output.join("音轨.mp3")).unwrap().len(), 8);
        assert_eq!(fs::read(output.join("音轨.mp3")).unwrap(), b"existing");
        assert!(fs::metadata(output.join("音轨 (2).mp3")).unwrap().len() > 0);
        assert!(!output.join("音轨.wav").exists());
    }

    #[test]
    fn mp3_conversion_failure_is_failed_and_preserves_original_audio() {
        let root = TestDirectory::new("mp3-failure");
        let cfg = staged_config(&root);
        let staging = cfg.work_dir(&root.0);
        fs::write(staging.join("sound.m4a"), vec![7u8; 1024]).unwrap();
        let mut item = QueueItem::new(1, "BV1test".into());
        item.audio_mp3 = true;
        let logs = std::cell::RefCell::new(Vec::new());

        let result = finalize_successful_download(
            &root.0,
            &cfg,
            &item,
            &ProcessControl::new(),
            chrono::Local::now(),
            &|line| logs.borrow_mut().push(line),
        );

        assert_eq!(result.status, QueueStatus::Failed, "{}", result.message);
        assert!(
            result.message.contains("MP3 转换失败"),
            "{}",
            result.message
        );
        let kept = root.0.join("output").join("sound.m4a");
        assert_eq!(fs::read(&kept).unwrap(), vec![7u8; 1024]);
        assert_eq!(PathBuf::from(&result.output_file), kept);
        assert!(!staging.exists());
        assert!(
            logs.borrow()
                .iter()
                .any(|line| line.contains("未找到 ffmpeg.exe"))
        );
    }

    #[test]
    fn stopping_before_conversion_returns_stopped_without_success() {
        let root = TestDirectory::new("mp3-stop");
        let cfg = staged_config(&root);
        let staging = cfg.work_dir(&root.0);
        fs::write(staging.join("sound.m4a"), vec![3u8; 1024]).unwrap();
        let mut item = QueueItem::new(1, "BV1test".into());
        item.audio_mp3 = true;
        let control = ProcessControl::new();
        control.stop();

        let result = finalize_successful_download(
            &root.0,
            &cfg,
            &item,
            &control,
            chrono::Local::now(),
            &|_| {},
        );

        assert_eq!(result.status, QueueStatus::Stopped);
        assert!(!root.0.join("output").join("sound.mp3").exists());
        assert!(!staging.exists());
    }

    #[test]
    fn successful_download_keeps_short_media_and_sidecars() {
        let root = TestDirectory::new("short-output");
        let cfg = staged_config(&root);
        let staging = cfg.work_dir(&root.0);
        fs::write(staging.join("short.mp4"), b"tiny valid output").unwrap();
        fs::write(staging.join("short.danmaku.xml"), b"<i/>").unwrap();
        let item = QueueItem::new(1, "BV1test".into());

        let result = finalize_successful_download(
            &root.0,
            &cfg,
            &item,
            &ProcessControl::new(),
            chrono::Local::now(),
            &|_| {},
        );

        assert_eq!(result.status, QueueStatus::Success, "{}", result.message);
        assert_eq!(fs::read(&result.output_file).unwrap(), b"tiny valid output");
        assert_eq!(
            fs::read(root.0.join("output").join("short.danmaku.xml")).unwrap(),
            b"<i/>"
        );
        assert!(!staging.exists());
    }
}
