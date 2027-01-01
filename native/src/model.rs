use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::util::{now_string, unique_destination};
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

pub const APP_VERSION: &str = "2.4.5";
pub const DEFAULT_DFN_PRIORITY: &str = "8K 超高清,杜比视界,HDR 真彩,4K 超清,1080P 高帧率,1080P 高码率,1080P 高清,720P 高清,480P 清晰,360P 流畅";
pub const SUPPORT_URL: &str = "https://api2.nzs233.xyz/eat/";
pub const PROJECT_URL: &str = "https://github.com/AnMo2077/bbdown_gui";
pub const REMOTE_DATA_URL_GITHUB_RAW: &str =
    "https://raw.githubusercontent.com/AnMo2077/bbdown_gui/main/bilidown.txt";
pub const REGISTRY_KEY: &str = r"Software\AnMokkk_Studio\BiliDownloader";
const REGISTRY_VALUE: &str = "Config";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GithubMirror {
    pub id: &'static str,
    pub host: &'static str,
}

pub const GITHUB_MIRRORS: &[GithubMirror] = &[
    GithubMirror {
        id: "gh-proxy",
        host: "gh-proxy.com",
    },
    GithubMirror {
        id: "ghproxy-net",
        host: "ghproxy.net",
    },
    GithubMirror {
        id: "gh-ddlc",
        host: "gh.ddlc.top",
    },
    GithubMirror {
        id: "ghfile",
        host: "ghfile.geekertao.top",
    },
    GithubMirror {
        id: "ghfast",
        host: "ghfast.top",
    },
];

fn find_github_mirror(id: &str) -> Option<GithubMirror> {
    let id = id.trim();
    GITHUB_MIRRORS
        .iter()
        .copied()
        .find(|mirror| mirror.id == id)
}

pub fn github_mirror(id: &str) -> GithubMirror {
    find_github_mirror(id).unwrap_or(GITHUB_MIRRORS[0])
}

fn deserialize_update_mirror<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let id = String::deserialize(d)?;
    // 已下线的镜像按未选择处理，让启动流程重新测速并等待用户确认。
    Ok(find_github_mirror(&id)
        .map(|mirror| mirror.id.to_owned())
        .unwrap_or_default())
}

impl GithubMirror {
    pub fn manifest_url(self) -> String {
        self.url_for(REMOTE_DATA_URL_GITHUB_RAW)
    }

    pub fn url_for(self, raw_url: &str) -> String {
        format!("https://{}/{}", self.host, raw_url.trim())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateChannel {
    GithubRaw,
    GithubMirror,
}

impl Default for UpdateChannel {
    fn default() -> Self {
        Self::GithubMirror
    }
}

impl UpdateChannel {
    pub fn id(self) -> &'static str {
        match self {
            Self::GithubRaw => "github-raw",
            Self::GithubMirror => "github-mirror",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::GithubRaw => "GitHub Raw（备用）",
            Self::GithubMirror => "GitHub 国内镜像（默认）",
        }
    }

    pub fn url_for_mirror(self, mirror_id: &str) -> String {
        match self {
            Self::GithubRaw => REMOTE_DATA_URL_GITHUB_RAW.to_string(),
            Self::GithubMirror => github_mirror(mirror_id).manifest_url(),
        }
    }

    pub fn from_value(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "github-raw" | "githubraw" | "github" | "raw" => Self::GithubRaw,
            _ => Self::GithubMirror,
        }
    }

    /// 国内镜像通道同样通过代理访问更新渠道 JSON，避免更新弹窗再次直连 GitHub。
    pub fn mirror_url(self, mirror_id: &str, url: &str) -> String {
        let trimmed = url.trim();
        if self == Self::GithubMirror && trimmed.starts_with("https://raw.githubusercontent.com/") {
            github_mirror(mirror_id).url_for(trimmed)
        } else {
            trimmed.to_string()
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    // 路径与工具
    pub work_dir: String,
    pub output_dir: String,
    pub ffmpeg_path: String,
    pub aria2c_path: String,
    // 凭证
    pub cookie: String,
    pub access_token: String,
    // 下载引擎
    pub use_aria2c: bool,
    pub aria2c_args: String,
    pub multi_thread: bool,
    // 编码与质量
    pub encoding_priority: String,
    pub dfn_priority: String,
    pub video_ascending: bool,
    pub audio_ascending: bool,
    pub video_only: bool,
    pub audio_only: bool,
    // 处理选项
    pub download_danmaku: bool,
    pub skip_mux: bool,
    pub skip_subtitle: bool,
    pub skip_cover: bool,
    pub skip_ai: bool,
    pub save_archives: bool,
    // API 设置
    pub use_tv_api: bool,
    pub use_app_api: bool,
    pub use_intl_api: bool,
    pub force_http: bool,
    pub allow_pcdn: bool,
    // 命名
    pub file_pattern: String,
    pub multi_file_pattern: String,
    // 网络
    pub delay_per_page: String,
    pub host: String,
    pub ep_host: String,
    pub area: String,
    pub language: String,
    pub user_agent: String,
    pub upos_host: String,
    // 外观
    pub appearance_mode: String,
    pub theme_color: String,
    /// 跟随 Windows 系统强调色；为 false 时使用 theme_color 指定的预设或自定义色。
    pub accent_follow_system: bool,
    pub window_mode: String,
    pub sidebar_collapsed: bool,
    /// 动效帧率上限；空字符串表示自动跟随窗口所在显示器的刷新率。
    pub fps_limit: String,
    // 日志 / 开发
    pub log_level: String,
    pub dev_mode: bool,
    pub check_video_url: String,
    /// 更新检测使用的唯一通道。
    pub update_channel: String,
    /// GitHub 国内镜像通道选用的镜像源 id；为空时启动测速并等待确认。
    #[serde(deserialize_with = "deserialize_update_mirror")]
    pub update_mirror: String,
    /// 保留旧 Web UI 或未来版本写入的未知字段，避免原生版保存时丢失。
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            work_dir: String::new(),
            output_dir: String::new(),
            ffmpeg_path: String::new(),
            aria2c_path: String::new(),
            cookie: String::new(),
            access_token: String::new(),
            use_aria2c: false,
            aria2c_args: "-x16 -s16 -j16 -k5M".into(),
            multi_thread: true,
            encoding_priority: "hevc,avc,av1".into(),
            dfn_priority: String::new(),
            video_ascending: false,
            audio_ascending: false,
            video_only: false,
            audio_only: false,
            download_danmaku: false,
            skip_mux: false,
            skip_subtitle: false,
            skip_cover: false,
            skip_ai: true,
            save_archives: false,
            use_tv_api: false,
            use_app_api: false,
            use_intl_api: false,
            force_http: true,
            allow_pcdn: false,
            file_pattern: String::new(),
            multi_file_pattern: String::new(),
            delay_per_page: "0".into(),
            host: String::new(),
            ep_host: String::new(),
            area: String::new(),
            language: String::new(),
            user_agent: String::new(),
            upos_host: String::new(),
            appearance_mode: "System".into(),
            theme_color: "blue".into(),
            accent_follow_system: false,
            window_mode: "native".into(),
            sidebar_collapsed: false,
            fps_limit: String::new(),
            log_level: "simple".into(),
            dev_mode: false,
            check_video_url: String::new(),
            update_channel: UpdateChannel::default().id().into(),
            update_mirror: String::new(),
            extra: BTreeMap::new(),
        }
    }
}

impl Config {
    fn legacy_path(home: &Path) -> PathBuf {
        home.join("gui_config.json")
    }

    pub fn registry_location() -> &'static str {
        r"HKCU\Software\AnMokkk_Studio\BiliDownloader"
    }

    fn read_registry() -> Option<Self> {
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(REGISTRY_KEY)
            .ok()?;
        let text: String = key.get_value(REGISTRY_VALUE).ok()?;
        serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
    }

    fn read_legacy_file(path: &Path) -> Option<Self> {
        fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(text.trim_start_matches('\u{feff}')).ok())
    }

    pub fn load(home: &Path) -> Self {
        if let Some(config) = Self::read_registry() {
            return config;
        }
        let mut legacy_paths = vec![Self::legacy_path(home)];
        if let Some(old_home) = crate::portable::legacy_data_dir() {
            legacy_paths.push(old_home.join("gui_config.json"));
        }
        for path in legacy_paths {
            if let Some(config) = Self::read_legacy_file(&path) {
                let _ = config.save(home);
                return config;
            }
        }
        Self::default()
    }

    pub fn save(&self, _home: &Path) -> Result<(), String> {
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(REGISTRY_KEY)
            .map_err(|error| format!("创建注册表项失败：{error}"))?;
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        key.set_value(REGISTRY_VALUE, &text)
            .map_err(|error| format!("保存设置到注册表失败：{error}"))
    }

    pub fn work_dir(&self, home: &Path) -> PathBuf {
        let raw = self.work_dir.trim();
        if raw.is_empty() {
            crate::portable::default_download_dir().unwrap_or_else(|| home.join("Downloads"))
        } else {
            PathBuf::from(raw)
        }
    }

    pub fn output_dir(&self, home: &Path) -> PathBuf {
        let raw = self.output_dir.trim();
        if raw.is_empty() {
            self.work_dir(home)
        } else {
            PathBuf::from(raw)
        }
    }

    pub fn ffmpeg_path(&self, home: &Path) -> PathBuf {
        let raw = self.ffmpeg_path.trim();
        if raw.is_empty() {
            crate::portable::tool_path(home, "ffmpeg.exe")
        } else {
            PathBuf::from(raw)
        }
    }

    pub fn aria2c_path(&self, home: &Path) -> PathBuf {
        let raw = self.aria2c_path.trim();
        if raw.is_empty() {
            crate::portable::tool_path(home, "aria2c.exe")
        } else {
            PathBuf::from(raw)
        }
    }

    pub fn dark(&self) -> bool {
        match self.appearance_mode.trim().to_ascii_lowercase().as_str() {
            "dark" => true,
            "light" => false,
            _ => crate::util::system_uses_dark(),
        }
    }

    pub fn update_channel(&self) -> UpdateChannel {
        UpdateChannel::from_value(&self.update_channel)
    }

    pub fn selected_mirror(&self) -> GithubMirror {
        github_mirror(&self.update_mirror)
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum QueueStatus {
    #[default]
    Pending,
    Downloading,
    Success,
    Failed,
    Stopped,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QueueItem {
    pub id: u64,
    pub url: String,
    #[serde(default = "default_page")]
    pub page: String,
    #[serde(default)]
    pub quality: String,
    #[serde(default)]
    pub video_only: bool,
    #[serde(default)]
    pub audio_mp3: bool,
    #[serde(default)]
    pub open_folder: bool,
    #[serde(default)]
    pub status: QueueStatus,
    #[serde(default)]
    pub progress: u8,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub output_file: String,
    #[serde(default)]
    pub output_dir: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaMode {
    VideoAndAudio,
    VideoOnly,
    AudioOnly,
    Mp3,
}

impl QueueItem {
    // 旧配置可能同时打开两个全局开关；统一按仅视频处理。
    pub fn media_mode(&self, cfg: &Config) -> MediaMode {
        if cfg.video_only {
            MediaMode::VideoOnly
        } else if self.audio_mp3 {
            MediaMode::Mp3
        } else if cfg.audio_only {
            MediaMode::AudioOnly
        } else if self.video_only {
            MediaMode::VideoOnly
        } else {
            MediaMode::VideoAndAudio
        }
    }

    pub fn new(id: u64, url: String) -> Self {
        Self {
            id,
            url,
            page: "ALL".into(),
            quality: String::new(),
            video_only: false,
            audio_mp3: false,
            open_folder: false,
            status: QueueStatus::Pending,
            progress: 0,
            message: "等待下载".into(),
            title: String::new(),
            output_file: String::new(),
            output_dir: String::new(),
        }
    }

    pub fn summary(&self, cfg: &Config) -> String {
        let mut parts = Vec::new();
        parts.push(if self.page.trim().is_empty() {
            "ALL".to_string()
        } else {
            self.page.trim().to_string()
        });
        let mode = self.media_mode(cfg);
        if mode == MediaMode::Mp3 {
            parts.push("MP3".into());
        } else if mode == MediaMode::AudioOnly {
            parts.push("仅音频".into());
        } else {
            parts.push(if self.quality.trim().is_empty() {
                "跟随全局清晰度".into()
            } else {
                self.quality.trim().to_string()
            });
            if mode == MediaMode::VideoOnly {
                parts.push("仅视频".into());
            }
        }
        parts.join(" · ")
    }
}

fn default_page() -> String {
    "ALL".into()
}

#[derive(Clone, Debug)]
pub struct TaskResult {
    pub status: QueueStatus,
    pub message: String,
    pub output_file: String,
    pub output_dir: String,
}

impl TaskResult {
    pub fn failed(message: impl Into<String>) -> Self {
        Self {
            status: QueueStatus::Failed,
            message: message.into(),
            output_file: String::new(),
            output_dir: String::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub url: String,
    pub time: String,
    pub success: bool,
}

pub fn load_history(home: &Path) -> Vec<HistoryEntry> {
    fs::read_to_string(home.join("download_history.json"))
        .ok()
        .and_then(|text| serde_json::from_str(text.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default()
}

pub fn save_history(home: &Path, history: &[HistoryEntry]) {
    if let Ok(text) = serde_json::to_string_pretty(history) {
        let _ = fs::write(home.join("download_history.json"), format!("{text}\n"));
    }
}

pub fn push_history(home: &Path, history: &mut Vec<HistoryEntry>, url: &str, success: bool) {
    history.insert(
        0,
        HistoryEntry {
            url: url.to_string(),
            time: now_string(),
            success,
        },
    );
    history.truncate(100);
    save_history(home, history);
}

pub fn load_queue(home: &Path) -> Vec<QueueItem> {
    let mut items: Vec<QueueItem> = fs::read_to_string(home.join("native_queue.json"))
        .ok()
        .and_then(|text| serde_json::from_str(text.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default();
    for item in &mut items {
        // 应用退出时仍在下载的任务，下次启动转为「已停止」，可由用户继续。
        if item.status == QueueStatus::Downloading {
            item.status = QueueStatus::Stopped;
            item.message = "上次任务已中断".into();
        }
    }
    items
}

pub fn save_queue(home: &Path, queue: &[QueueItem]) {
    if let Ok(text) = serde_json::to_string_pretty(queue) {
        let _ = fs::write(home.join("native_queue.json"), format!("{text}\n"));
    }
}

/// 把一次粘贴的文本拆成链接 / 视频号列表，支持换行、空格与中英文逗号。
pub fn normalize_targets(raw: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for token in raw.split(|c: char| c.is_whitespace() || c == ',' || c == '，') {
        let token = token.trim().trim_matches('"').trim_matches('\'');
        if token.is_empty() || token.len() > 2048 {
            continue;
        }
        if token.chars().any(|c| c.is_control()) {
            continue;
        }
        if seen.insert(token.to_string()) {
            out.push(token.to_string());
        }
    }
    out
}

/// 与 app/bbdown.py 的 build_args 保持一致；显式传入 -p ALL 以修复番剧只下第 1 集的问题。
pub fn build_args(cfg: &Config, item: &QueueItem, home: &Path) -> Vec<String> {
    let mut args = vec![item.url.clone()];
    let page = if item.page.trim().is_empty() {
        "ALL"
    } else {
        item.page.trim()
    };
    args.extend(["-p".into(), page.into()]);

    let encoding = cfg.encoding_priority.trim();
    if !encoding.is_empty() {
        args.extend(["-e".into(), encoding.into()]);
    }

    let item_quality = item.quality.trim();
    let global_quality = cfg.dfn_priority.trim();
    let quality = if !item_quality.is_empty() {
        item_quality
    } else if !global_quality.is_empty() {
        global_quality
    } else {
        DEFAULT_DFN_PRIORITY
    };
    let mode = item.media_mode(cfg);
    let audio_mp3 = mode == MediaMode::Mp3;
    let audio_only = audio_mp3 || mode == MediaMode::AudioOnly;
    if !audio_only && !quality.is_empty() {
        args.extend(["-q".into(), quality.into()]);
    }

    args.extend([
        "--work-dir".into(),
        cfg.work_dir(home).to_string_lossy().into_owned(),
    ]);

    let ffmpeg = cfg.ffmpeg_path(home);
    if !cfg.ffmpeg_path.trim().is_empty() || ffmpeg.is_file() {
        args.extend([
            "--ffmpeg-path".into(),
            ffmpeg.to_string_lossy().into_owned(),
        ]);
    }
    let aria2c = cfg.aria2c_path(home);
    if cfg.use_aria2c && (!cfg.aria2c_path.trim().is_empty() || aria2c.is_file()) {
        args.extend([
            "--aria2c-path".into(),
            aria2c.to_string_lossy().into_owned(),
        ]);
    }
    if cfg.use_aria2c {
        args.push("--use-aria2c".into());
        let aria_args = cfg.aria2c_args.trim();
        if !aria_args.is_empty() {
            args.extend(["--aria2c-args".into(), aria_args.into()]);
        }
    }
    if cfg.multi_thread {
        args.push("--multi-thread".into());
    }
    if mode == MediaMode::VideoOnly {
        args.push("--video-only".into());
    }
    if audio_only {
        args.push("--audio-only".into());
    }
    if cfg.download_danmaku && !audio_mp3 {
        args.push("--download-danmaku".into());
    }
    if cfg.skip_mux {
        args.push("--skip-mux".into());
    }
    if cfg.skip_subtitle || audio_mp3 {
        args.push("--skip-subtitle".into());
    }
    if cfg.skip_cover || audio_mp3 {
        args.push("--skip-cover".into());
    }
    if cfg.skip_ai {
        args.push("--skip-ai".into());
    }
    if cfg.save_archives {
        args.push("--save-archives-to-file".into());
    }
    if cfg.use_tv_api {
        args.push("--use-tv-api".into());
    }
    if cfg.use_app_api {
        args.push("--use-app-api".into());
    }
    if cfg.use_intl_api {
        args.push("--use-intl-api".into());
    }
    if cfg.force_http {
        args.push("--force-http".into());
    }
    if cfg.allow_pcdn {
        args.push("--allow-pcdn".into());
    }
    if cfg.video_ascending {
        args.push("--video-ascending".into());
    }
    if cfg.audio_ascending {
        args.push("--audio-ascending".into());
    }
    let pattern = cfg.file_pattern.trim();
    if !pattern.is_empty() {
        args.extend(["--file-pattern".into(), pattern.into()]);
    }
    let multi_pattern = cfg.multi_file_pattern.trim();
    if !multi_pattern.is_empty() {
        args.extend(["--multi-file-pattern".into(), multi_pattern.into()]);
    }
    let delay = cfg.delay_per_page.trim();
    if !delay.is_empty() && delay != "0" {
        args.extend(["--delay-per-page".into(), delay.into()]);
    }
    for (value, flag) in [
        (&cfg.host, "--host"),
        (&cfg.ep_host, "--ep-host"),
        (&cfg.area, "--area"),
        (&cfg.language, "--language"),
        (&cfg.user_agent, "--user-agent"),
        (&cfg.upos_host, "--upos-host"),
    ] {
        let value = value.trim();
        if !value.is_empty() {
            args.extend([flag.into(), value.into()]);
        }
    }
    let cookie = cfg.cookie.trim();
    if !cookie.is_empty() {
        args.extend(["--cookie".into(), cookie.into()]);
    }
    let token = cfg.access_token.trim();
    if !token.is_empty() {
        args.extend(["--access-token".into(), token.into()]);
    }
    args
}

pub fn parse_progress(line: &str) -> Option<u8> {
    if line.contains("://") {
        return None;
    }
    static PERCENT_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let percent_re = PERCENT_RE
        .get_or_init(|| regex::Regex::new(r"(\d{1,3}(?:\.\d+)?)\s*%").expect("progress regex"));
    if let Some(caps) = percent_re.captures(line) {
        let value = caps.get(1)?.as_str().parse::<f32>().ok()?;
        return Some(value.clamp(0.0, 100.0).round() as u8);
    }
    static BAR_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let bar_re =
        BAR_RE.get_or_init(|| regex::Regex::new(r"\[(=+)\s*\]").expect("progress bar regex"));
    let caps = bar_re.captures(line)?;
    let filled = caps.get(1)?.as_str().len();
    Some(((filled as f32 / 40.0) * 100.0).clamp(0.0, 100.0) as u8)
}

pub fn version_tuple(text: &str) -> Vec<u32> {
    let parts: Vec<u32> = text
        .replace('-', ".")
        .split('.')
        .map(|chunk| {
            let digits: String = chunk.chars().filter(|c| c.is_ascii_digit()).collect();
            digits.parse::<u32>().unwrap_or(0)
        })
        .collect();
    if parts.is_empty() { vec![0] } else { parts }
}

pub fn version_is_newer(remote: &str, current: &str) -> bool {
    let a = version_tuple(remote);
    let b = version_tuple(current);
    let len = a.len().max(b.len());
    for i in 0..len {
        let av = a.get(i).copied().unwrap_or(0);
        let bv = b.get(i).copied().unwrap_or(0);
        if av != bv {
            return av > bv;
        }
    }
    false
}

#[derive(Clone, Debug, Default)]
pub struct RemoteInfo {
    pub ad: String,
    pub log: String,
    pub prog_ver: String,
    pub update: String,
    pub url: String,
    pub update_json_url: String,
    pub fetched: bool,
    pub error: String,
}

#[derive(Clone, Debug)]
pub struct UpdateLink {
    pub name: String,
    pub url: String,
}

fn remote_field<'a>(text: &'a str, key: &str) -> &'a str {
    text.lines()
        .find_map(|line| line.strip_prefix(key).map(str::trim))
        .unwrap_or("")
}

pub fn parse_remote(text: &str) -> RemoteInfo {
    let ad = remote_field(text, "ad=");
    let log = remote_field(text, "log=");
    RemoteInfo {
        ad: if ad.is_empty() {
            "暂无公告".into()
        } else {
            ad.replace("\\r\\n", "\n")
                .replace("\\n", "\n")
                .replace("\\r", "\n")
        },
        log: log
            .replace("\\r\\n", "\n")
            .replace("\\n", "\n")
            .replace("\\r", "\n"),
        prog_ver: remote_field(text, "prog_ver=").into(),
        update: remote_field(text, "update=").to_ascii_lowercase(),
        url: remote_field(text, "url=").into(),
        update_json_url: {
            let value = remote_field(text, "updatejsonurl=");
            if value.is_empty() {
                remote_field(text, "update_json_url=").into()
            } else {
                value.into()
            }
        },
        fetched: true,
        error: String::new(),
    }
}

pub fn parse_update_links(payload: &Value) -> Vec<UpdateLink> {
    let mut links: Vec<UpdateLink> = Vec::new();
    let mut push = |name: String, url: String| {
        let url = url.trim().to_string();
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return;
        }
        if links.iter().any(|item| item.url == url) {
            return;
        }
        let name = if name.trim().is_empty() {
            format!("下载 {}", links.len() + 1)
        } else {
            name.trim().chars().take(60).collect()
        };
        links.push(UpdateLink { name, url });
    };

    fn walk(value: &Value, push: &mut impl FnMut(String, String)) {
        match value {
            Value::Array(items) => {
                for item in items {
                    match item {
                        Value::String(url) => push(String::new(), url.clone()),
                        Value::Object(map) => {
                            let name = map
                                .get("name")
                                .or_else(|| map.get("title"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let url = map
                                .get("url")
                                .or_else(|| map.get("link"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            push(name, url);
                        }
                        _ => {}
                    }
                }
            }
            Value::Object(map) => {
                for key in ["urls", "links", "downloads", "items", "data"] {
                    if let Some(child) = map.get(key) {
                        walk(child, push);
                    }
                }
                for index in 1..=20 {
                    let url_key = format!("url{index}");
                    let alt_key = format!("url_{index}");
                    let value = map.get(&url_key).or_else(|| map.get(&alt_key));
                    match value {
                        Some(Value::Object(item)) => {
                            let name = item
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let url = item
                                .get("url")
                                .or_else(|| item.get("link"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            push(name, url);
                        }
                        Some(Value::String(url)) => {
                            let mut name = String::new();
                            for key in [
                                format!("url{index}name"),
                                format!("url_{index}_name"),
                                format!("url{index}_name"),
                                format!("name{index}"),
                            ] {
                                if let Some(found) = map.get(&key).and_then(Value::as_str) {
                                    name = found.to_string();
                                    break;
                                }
                            }
                            push(name, url.clone());
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    match payload {
        Value::Array(_) | Value::Object(_) => walk(payload, &mut push),
        _ => {}
    }
    links.truncate(12);
    links
}

/// 把本次下载生成的视频/文件夹移动到归集目录，并返回最新的媒体文件。
///
/// `cfg.work_dir` 必须是本任务独占的暂存目录。归集失败时返回错误，调用方不得删除
/// 暂存目录；已经成功移走的文件仍在目标目录中。
pub fn collect_outputs(
    cfg: &Config,
    home: &Path,
    started_at: chrono::DateTime<chrono::Local>,
) -> Result<(String, String), String> {
    const MEDIA_EXTENSIONS: &[&str] = &[
        ".mp4", ".mkv", ".flv", ".webm", ".ts", ".m4s", ".avi", ".m4a", ".aac", ".flac", ".wav",
        ".ogg", ".opus", ".wma", ".eac3", ".ac3", ".mp3",
    ];
    fn is_media(path: &Path) -> bool {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        MEDIA_EXTENSIONS.iter().any(|ext| name.ends_with(ext))
    }
    fn fresh(path: &Path, started_at: chrono::DateTime<chrono::Local>) -> bool {
        let Ok(meta) = fs::metadata(path) else {
            return false;
        };
        if meta.len() == 0 {
            return false;
        }
        let Ok(modified) = meta.modified() else {
            return false;
        };
        let dt = chrono::DateTime::<chrono::Local>::from(modified);
        dt >= started_at - chrono::Duration::seconds(10)
    }
    fn newest_media(root: &Path, started_at: chrono::DateTime<chrono::Local>) -> Option<PathBuf> {
        fn visit(
            dir: &Path,
            depth: usize,
            started_at: chrono::DateTime<chrono::Local>,
            best: &mut Option<(std::time::SystemTime, PathBuf)>,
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
                    visit(&path, depth + 1, started_at, best);
                } else if is_media(&path) && fresh(&path, started_at) {
                    if let Ok(meta) = fs::metadata(&path) {
                        if let Ok(modified) = meta.modified() {
                            if best.as_ref().is_none_or(|(time, _)| modified > *time) {
                                *best = Some((modified, path));
                            }
                        }
                    }
                }
            }
        }
        let mut best = None;
        visit(root, 0, started_at, &mut best);
        best.map(|(_, path)| path)
    }

    let source = cfg.work_dir(home);
    let target = cfg.output_dir(home);
    fs::create_dir_all(&target)
        .map_err(|error| format!("无法创建归集目录 {}：{error}", target.display()))?;
    let source_abs = fs::canonicalize(&source)
        .map_err(|error| format!("无法读取暂存目录 {}：{error}", source.display()))?;
    let target_abs = fs::canonicalize(&target)
        .map_err(|error| format!("无法读取归集目录 {}：{error}", target.display()))?;
    let mut moved: Vec<PathBuf> = Vec::new();

    fn copy_dir(source: &Path, destination: &Path) -> std::io::Result<()> {
        fs::create_dir_all(destination)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            let path = entry.path();
            let target = destination.join(entry.file_name());
            if path.is_dir() {
                copy_dir(&path, &target)?;
            } else {
                fs::copy(&path, &target)?;
            }
        }
        Ok(())
    }

    fn move_entry(source: &Path, destination: &Path) -> Result<(), String> {
        if fs::rename(source, destination).is_ok() {
            return Ok(());
        }
        // rename 不能跨盘符；回退为复制后删除，保证归集目录可在另一块磁盘。
        let meta = fs::metadata(source).map_err(|error| format!("无法读取待归集文件：{error}"))?;
        if meta.is_dir() {
            if let Err(error) = copy_dir(source, destination) {
                let _ = fs::remove_dir_all(destination);
                return Err(format!("复制目录失败：{error}"));
            }
            return fs::remove_dir_all(source)
                .map_err(|error| format!("目录已复制但无法清理暂存内容：{error}"));
        }
        let copied = match fs::copy(source, destination) {
            Ok(copied) => copied,
            Err(error) => {
                let _ = fs::remove_file(destination);
                return Err(format!("复制文件失败：{error}"));
            }
        };
        if copied != meta.len() {
            let _ = fs::remove_file(destination);
            return Err(format!(
                "复制校验失败：应为 {} 字节，实际写入 {} 字节",
                meta.len(),
                copied
            ));
        }
        fs::remove_file(source).map_err(|error| format!("文件已复制但无法清理暂存内容：{error}"))
    }

    if source_abs == target_abs {
        return Ok((
            newest_media(&target, started_at)
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default(),
            target.to_string_lossy().into_owned(),
        ));
    }

    let entries = fs::read_dir(&source)
        .map_err(|error| format!("无法读取暂存目录 {}：{error}", source.display()))?;
    let mut paths: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("读取暂存目录条目失败：{error}"))?;
        paths.push(entry.path());
    }
    paths.sort();
    for path in paths {
        let Some(name) = path.file_name() else {
            continue;
        };
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        // 暂存目录由单个任务独占：除隐藏文件外，成功下载产生的媒体、弹幕、封面、字幕
        // 等顶层产物都要一并归集，不能只按媒体扩展名筛选后删掉其他内容。
        let should_move = if path.is_file() {
            fresh(&path, started_at)
        } else {
            path.is_dir() && newest_media(&path, started_at).is_some()
        };
        if !should_move {
            continue;
        }
        let destination = unique_destination(&target, name);
        if let Err(error) = move_entry(&path, &destination) {
            return Err(format!(
                "归集 {} 失败：{error}。尚未归集的下载文件保留在 {}",
                name.to_string_lossy(),
                source.display()
            ));
        }
        moved.push(destination);
    }

    let mut final_file: Option<PathBuf> = None;
    for destination in &moved {
        if destination.is_file() && is_media(destination) {
            final_file = Some(destination.clone());
            break;
        }
        if let Some(found) = newest_media(destination, started_at) {
            final_file = Some(found);
            break;
        }
    }
    Ok((
        final_file
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        target.to_string_lossy().into_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn all_pages_is_explicit_and_audio_mp3_disables_quality() {
        let cfg = Config::default();
        let mut item = QueueItem::new(1, "ss5020".into());
        item.quality = "4K 超清".into();
        item.audio_mp3 = true;
        let args = build_args(&cfg, &item, Path::new("C:/home"));
        assert!(args.windows(2).any(|w| w == ["-p", "ALL"]));
        assert!(!args.iter().any(|a| a == "-q"));
        assert!(args.iter().any(|a| a == "--audio-only"));
        assert!(args.iter().any(|a| a == "--skip-cover"));
        assert!(args.iter().any(|a| a == "--skip-subtitle"));
    }

    #[test]
    fn global_media_mode_overrides_conflicting_task_flags() {
        let mut item = QueueItem::new(1, "BV1test".into());
        item.video_only = true;
        let audio = Config {
            audio_only: true,
            ..Config::default()
        };
        let args = build_args(&audio, &item, Path::new("C:/home"));
        assert!(args.iter().any(|arg| arg == "--audio-only"));
        assert!(!args.iter().any(|arg| arg == "--video-only" || arg == "-q"));

        item.video_only = false;
        item.audio_mp3 = true;
        let video = Config {
            video_only: true,
            ..Config::default()
        };
        let args = build_args(&video, &item, Path::new("C:/home"));
        assert!(args.iter().any(|arg| arg == "--video-only"));
        assert!(!args.iter().any(|arg| arg == "--audio-only"));
        assert!(args.iter().any(|arg| arg == "-q"));
    }

    #[test]
    fn quality_is_forwarded_for_video() {
        let cfg = Config::default();
        let mut item = QueueItem::new(1, "BV1xx".into());
        item.page = "2".into();
        item.quality = "1080P 高码率".into();
        let args = build_args(&cfg, &item, Path::new("C:/home"));
        assert!(args.windows(2).any(|w| w == ["-p", "2"]));
        assert!(args.windows(2).any(|w| w == ["-q", "1080P 高码率"]));
        let work_dir = cfg.work_dir(Path::new("C:/home"));
        assert!(
            args.windows(2)
                .any(|pair| pair[0] == "--work-dir" && Path::new(&pair[1]) == work_dir)
        );
        let automatic = build_args(
            &cfg,
            &QueueItem::new(2, "BV1yy".into()),
            Path::new("C:/home"),
        );
        assert!(automatic.windows(2).any(|w| {
            w[0] == "-q"
                && w[1]
                    == "8K 超高清,杜比视界,HDR 真彩,4K 超清,1080P 高帧率,1080P 高码率,1080P 高清,720P 高清,480P 清晰,360P 流畅"
        }));
        assert!(cfg.dfn_priority.is_empty());

        let mut manual_cfg = Config::default();
        manual_cfg.dfn_priority = "720P 高清".into();
        let manual = build_args(
            &manual_cfg,
            &QueueItem::new(3, "BV1zz".into()),
            Path::new("C:/home"),
        );
        assert!(manual.windows(2).any(|w| w == ["-q", "720P 高清"]));
    }

    #[test]
    fn targets_split_on_whitespace_and_chinese_comma() {
        let raw = " BV1abc\nss5020,av123，BV1abc \t ep34489 ";
        assert_eq!(
            normalize_targets(raw),
            vec!["BV1abc", "ss5020", "av123", "ep34489"]
        );
    }

    #[test]
    fn progress_ignores_urls_and_reads_bars() {
        assert_eq!(parse_progress("https://example.com/50%20file"), None);
        assert_eq!(parse_progress("下载进度 85.6%"), Some(86));
        assert_eq!(parse_progress("[========  ]"), Some(20));
    }

    #[test]
    fn version_compare_handles_prefix_and_missing_parts() {
        assert!(version_is_newer("v2.2.2", "2.2.1"));
        assert!(!version_is_newer("2.2.1", "2.2.1"));
        assert!(version_is_newer("2.3", "2.2.9"));
        assert!(!version_is_newer("2.2", "2.2.0"));
        // 与旧版 Web UI 的 _version_tuple 一致：连字符先转成点，再取每个片段中的全部数字。
        assert!(version_is_newer("2.3.0-beta1", "2.3.0"));
        assert_eq!(version_tuple("v2.2.1"), vec![2, 2, 1]);
        assert_eq!(version_tuple("2.2-fix"), vec![2, 2, 0]);
    }

    #[test]
    fn remote_text_unescapes_newlines() {
        let info = parse_remote(
            "prog_ver=2.2.2\nad=第一行\\n第二行\nlog=fix\\r\\nmore\nupdate=y\nurl=https://a\nupdatejsonurl=https://b\n",
        );
        assert_eq!(info.prog_ver, "2.2.2");
        assert_eq!(info.ad, "第一行\n第二行");
        assert_eq!(info.log, "fix\nmore");
        assert!(version_is_newer(&info.prog_ver, "2.2.1"));
    }

    #[test]
    fn update_links_support_flat_and_object_shapes() {
        let flat = json!({
            "url1": "https://example.com/setup.exe",
            "url1name": "蓝奏云",
            "url2": "https://example.com/other",
            "data": {"links": [{"title": "GitHub", "link": "https://github.com/a/b"}]}
        });
        let links = parse_update_links(&flat);
        assert_eq!(links.len(), 3);
        // 与旧 Web 后端一致：先处理通用 links/data，再处理平铺的 urlN。
        assert_eq!(links[0].name, "GitHub");
        assert_eq!(links[1].name, "蓝奏云");
        assert_eq!(links[2].name, "下载 3");

        // 当前远端 update-links.json 的平铺结构：urlN 与 urlNname 成对出现。
        let remote_shape = json!({
            "url1": "https://github.com/AnMo2077/bbdown_gui/releases/latest",
            "url1name": "GitHub Releases(推荐)",
            "url2": "https://yun.139.com/shareweb/#/w/i/2yA8KJEjhopsu",
            "url2name": "移动云盘(国内用户)"
        });
        let channels = parse_update_links(&remote_shape);
        assert_eq!(channels.len(), 2);
        assert_eq!(channels[0].name, "GitHub Releases(推荐)");
        assert_eq!(channels[1].name, "移动云盘(国内用户)");
    }

    #[test]
    fn update_channel_defaults_to_github_mirror_and_selects_alternatives() {
        let cfg = Config::default();
        assert_eq!(cfg.update_channel(), UpdateChannel::GithubMirror);
        assert_eq!(cfg.update_mirror, "");
        assert_eq!(cfg.selected_mirror().id, "gh-proxy");
        assert_eq!(
            UpdateChannel::from_value("github-raw"),
            UpdateChannel::GithubRaw
        );
        assert_eq!(
            UpdateChannel::from_value("domestic"),
            UpdateChannel::GithubMirror
        );
        assert_eq!(
            UpdateChannel::from_value("unknown"),
            UpdateChannel::GithubMirror
        );
        assert!(
            UpdateChannel::GithubRaw
                .url_for_mirror("gh-proxy")
                .contains("raw.githubusercontent.com")
        );
        assert_eq!(
            UpdateChannel::GithubMirror.url_for_mirror("gh-proxy"),
            format!("https://gh-proxy.com/{REMOTE_DATA_URL_GITHUB_RAW}")
        );
        assert_eq!(
            UpdateChannel::GithubMirror.mirror_url(
                "ghproxy-net",
                "https://raw.githubusercontent.com/AnMo2077/bbdown_gui/main/update-links.json"
            ),
            "https://ghproxy.net/https://raw.githubusercontent.com/AnMo2077/bbdown_gui/main/update-links.json"
        );
        assert_eq!(
            UpdateChannel::GithubRaw.mirror_url("gh-proxy", REMOTE_DATA_URL_GITHUB_RAW),
            REMOTE_DATA_URL_GITHUB_RAW
        );
        assert_eq!(github_mirror("missing").id, "gh-proxy");
    }

    #[test]
    fn retired_mirrors_reset_selection_without_changing_channel_or_other_settings() {
        for id in ["jsdelivr", "unknown", "  "] {
            let cfg: Config = serde_json::from_value(json!({
                "update_mirror": id, "theme_color": "green", "custom_setting": 42
            }))
            .unwrap();
            assert_eq!(cfg.update_channel(), UpdateChannel::GithubMirror);
            assert!(cfg.update_mirror.is_empty());
            assert_eq!(cfg.theme_color, "green");
            assert_eq!(cfg.extra["custom_setting"], 42);
        }
        let raw: Config =
            serde_json::from_str(r#"{"update_channel":"github-raw","update_mirror":"jsdelivr"}"#)
                .unwrap();
        assert_eq!(raw.update_channel(), UpdateChannel::GithubRaw);
        assert!(raw.update_mirror.is_empty());
        let kept: Config = serde_json::from_str(r#"{"update_mirror":" ghproxy-net "}"#).unwrap();
        assert_eq!(kept.update_mirror, "ghproxy-net");
    }

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new(name: &str) -> Self {
            let nonce = std::time::SystemTime::now()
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

    #[test]
    fn collect_outputs_moves_media_and_sidecars_without_overwriting() {
        let root = TestDirectory::new("collect-success");
        let source = root.0.join("staging");
        let target = root.0.join("output");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&target).unwrap();
        fs::write(source.join("clip.mp4"), b"new video").unwrap();
        fs::write(source.join("clip.danmaku.xml"), b"<i/>").unwrap();
        fs::write(target.join("clip.mp4"), b"existing video").unwrap();
        let cfg = Config {
            work_dir: source.to_string_lossy().into_owned(),
            output_dir: target.to_string_lossy().into_owned(),
            ..Config::default()
        };

        let (file, directory) =
            collect_outputs(&cfg, &root.0, chrono::Local::now()).expect("collection should work");
        let file = PathBuf::from(file);
        assert_eq!(file.parent(), Some(target.as_path()));
        assert!(
            file.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("clip (")
        );
        assert_eq!(fs::read(&file).unwrap(), b"new video");
        assert_eq!(
            fs::read(target.join("clip.mp4")).unwrap(),
            b"existing video"
        );
        assert_eq!(fs::read(target.join("clip.danmaku.xml")).unwrap(), b"<i/>");
        assert!(!source.join("clip.mp4").exists());
        assert!(!source.join("clip.danmaku.xml").exists());
        assert_eq!(PathBuf::from(directory), target);
    }

    #[test]
    fn collect_outputs_reports_failure_and_leaves_staging_intact() {
        let root = TestDirectory::new("collect-failure");
        let source = root.0.join("staging");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("episode.m4s"), b"downloaded bytes").unwrap();
        let blocker = root.0.join("not-a-directory");
        fs::write(&blocker, b"file").unwrap();
        let cfg = Config {
            work_dir: source.to_string_lossy().into_owned(),
            output_dir: blocker.join("nested").to_string_lossy().into_owned(),
            ..Config::default()
        };

        let error = collect_outputs(&cfg, &root.0, chrono::Local::now())
            .expect_err("an unusable target must be reported");
        assert!(error.contains("无法创建归集目录"), "{error}");
        assert_eq!(
            fs::read(source.join("episode.m4s")).unwrap(),
            b"downloaded bytes"
        );
    }
}
