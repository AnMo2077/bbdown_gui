use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::model::{
    APP_VERSION, Config, GITHUB_MIRRORS, PROJECT_URL, RemoteInfo, UpdateChannel, UpdateLink,
    parse_remote, parse_update_links,
};
use crate::util::decode_bytes;

const NAV_URL: &str = "https://api.bilibili.com/x/web-interface/nav";
const QR_GENERATE_URL: &str = "https://passport.bilibili.com/x/passport-login/web/qrcode/generate";
const QR_POLL_URL: &str = "https://passport.bilibili.com/x/passport-login/web/qrcode/poll";
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const COOKIE_KEYS: &[&str] = &[
    "SESSDATA",
    "bili_jct",
    "DedeUserID",
    "DedeUserID__ckMd5",
    "sid",
];

#[derive(Clone, Debug)]
pub struct AccountInfo {
    pub logged_in: bool,
    pub mid: String,
    pub uname: String,
    pub membership: String,
    pub vip_label: String,
    pub level: Option<i64>,
    pub source: String,
    pub message: String,
    pub judgment: String,
    pub lines: Vec<String>,
    pub detail: String,
    pub error: String,
}

impl Default for AccountInfo {
    fn default() -> Self {
        Self {
            logged_in: false,
            mid: String::new(),
            uname: String::new(),
            membership: "未登录".into(),
            vip_label: String::new(),
            level: None,
            source: String::new(),
            message: "尚未检测登录状态".into(),
            judgment: "未登录".into(),
            lines: Vec::new(),
            detail: String::new(),
            error: String::new(),
        }
    }
}

impl AccountInfo {
    fn unlogged(error: impl Into<String>, message: impl Into<String>, judgment: &str) -> Self {
        let error = error.into();
        let detail = serde_json::to_string_pretty(&json!({
            "ok": false,
            "error": error,
        }))
        .unwrap_or_default();
        Self {
            logged_in: false,
            membership: "未登录".into(),
            message: message.into(),
            judgment: judgment.into(),
            detail,
            error,
            ..Default::default()
        }
    }

    pub fn display_name(&self) -> &str {
        if self.uname.trim().is_empty() {
            if self.mid.trim().is_empty() {
                "未登录"
            } else {
                "B 站用户"
            }
        } else {
            self.uname.trim()
        }
    }

    pub fn avatar_initial(&self) -> String {
        self.display_name()
            .chars()
            .next()
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_else(|| "B".to_string())
    }
}

pub fn http_client(timeout: Duration) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(timeout)
        .user_agent(UA)
        .build()
        .map_err(|e| format!("创建 HTTP 客户端失败：{e}"))
}

pub fn read_cookie(home: &Path, cfg: &Config) -> (String, String) {
    if let Ok(text) = fs::read_to_string(home.join("BBDown.data")) {
        let text = text.trim().to_string();
        if text.contains("SESSDATA=") {
            return (text, "BBDown.data".into());
        }
    }
    let cookie = cfg.cookie.trim().to_string();
    if cookie.contains("SESSDATA=") {
        (cookie, "设置 Cookie".into())
    } else {
        (String::new(), String::new())
    }
}

fn stringify_api_value(value: Option<&Value>) -> String {
    match value {
        None => "—".into(),
        Some(Value::Null) => "null".into(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    }
}

fn as_i64(value: Option<&Value>) -> Option<i64> {
    value.and_then(|v| {
        v.as_i64()
            .or_else(|| v.as_str().and_then(|s| s.parse::<i64>().ok()))
    })
}

fn vip_fields(nav: &Value) -> (Option<i64>, Option<i64>, String) {
    let vip = nav.get("vip");
    let status = as_i64(vip.and_then(|v| v.get("status"))).or_else(|| as_i64(nav.get("vipStatus")));
    let vip_type = as_i64(vip.and_then(|v| v.get("type"))).or_else(|| as_i64(nav.get("vipType")));
    let mut label = vip
        .and_then(|v| v.get("label"))
        .and_then(|v| v.get("text"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if label.is_empty() {
        label = mav_label(nav.get("vip_label"));
    }
    (status, vip_type, label)
}

fn mav_label(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Object(map)) => map
            .get("text")
            .or_else(|| map.get("label"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        _ => String::new(),
    }
}

/// 只使用 nav 接口的 isLogin / vip 字段判断会员，绝不根据清晰度推断。
fn account_from_nav(payload: &Value, source: &str) -> AccountInfo {
    let nav = payload.get("data").cloned().unwrap_or_else(|| json!({}));
    let logged_in = nav.get("isLogin").and_then(Value::as_bool).unwrap_or(false);
    let mid = stringify_api_value(nav.get("mid"));
    let mid = if mid == "null" || mid == "—" {
        String::new()
    } else {
        mid
    };
    let uname = nav
        .get("uname")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let (vip_status, vip_type, vip_label) = vip_fields(&nav);
    let is_vip = vip_status == Some(1) && vip_type.unwrap_or(0) > 0;
    let membership = if !logged_in {
        "未登录"
    } else if vip_status.is_none() && vip_type.is_none() {
        "未知"
    } else if is_vip {
        "大会员"
    } else {
        "普通用户"
    };
    let level = as_i64(
        nav.get("level_info")
            .and_then(|info| info.get("current_level")),
    );
    let logged_in = logged_in && !mid.is_empty();
    let summary = json!({
        "isLogin": logged_in,
        "mid": nav.get("mid"),
        "uname": nav.get("uname"),
        "vipStatus": nav.get("vipStatus").or_else(|| nav.get("vip").and_then(|v| v.get("status"))),
        "vipType": nav.get("vipType").or_else(|| nav.get("vip").and_then(|v| v.get("type"))),
        "vipLabel": vip_label,
        "level": level,
    });
    let lines = vec![
        format!("isLogin: {logged_in}"),
        format!("mid: {}", stringify_api_value(summary.get("mid"))),
        format!("uname: {}", stringify_api_value(summary.get("uname"))),
        format!(
            "vipStatus: {}",
            stringify_api_value(summary.get("vipStatus"))
        ),
        format!("vipType: {}", stringify_api_value(summary.get("vipType"))),
        format!(
            "vipLabel: {}",
            if vip_label.is_empty() {
                "—".to_string()
            } else {
                vip_label.clone()
            }
        ),
        format!("level: {}", stringify_api_value(summary.get("level"))),
    ];
    let judgment = if logged_in {
        if uname.is_empty() {
            format!("登录状态正常：UID {mid}")
        } else {
            format!("登录状态正常：UID {mid}（{uname}）")
        }
    } else {
        "未登录或凭证已失效".into()
    };
    let detail = serde_json::to_string_pretty(&json!({
        "code": payload.get("code"),
        "message": payload.get("message"),
        "data": summary,
    }))
    .unwrap_or_default();
    AccountInfo {
        logged_in,
        mid,
        uname,
        membership: membership.into(),
        vip_label,
        level,
        source: source.into(),
        message: if logged_in {
            "登录状态正常".into()
        } else {
            "未登录或凭证已失效".into()
        },
        judgment,
        lines,
        detail,
        error: if logged_in {
            String::new()
        } else {
            payload
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        },
    }
}

pub fn check_login(home: &Path, cfg: &Config) -> AccountInfo {
    let (cookie, source) = read_cookie(home, cfg);
    if cookie.is_empty() {
        return AccountInfo::unlogged(
            "未在 BBDown.data 或设置中找到有效 Cookie",
            "未登录",
            "未登录（未找到有效 Cookie）",
        );
    }
    let client = match http_client(Duration::from_secs(10)) {
        Ok(client) => client,
        Err(err) => return AccountInfo::unlogged(err.clone(), "登录检测失败", &err),
    };
    let response = match client
        .get(NAV_URL)
        .header("Cookie", &cookie)
        .header("Referer", "https://www.bilibili.com/")
        .header("Accept-Language", "zh-CN,zh;q=0.9")
        .send()
    {
        Ok(response) => response,
        Err(err) => {
            let message = format!("登录检测失败：{err}");
            let mut info = AccountInfo::unlogged(message.clone(), "登录检测失败", "登录检测失败");
            info.membership = "未知".into();
            info.lines = vec![format!("error: {err}")];
            info.error = message;
            return info;
        }
    };
    let payload: Value = match response.json() {
        Ok(payload) => payload,
        Err(err) => {
            let message = format!("登录检测失败：接口返回格式无效（{err}）");
            let mut info = AccountInfo::unlogged(message.clone(), "登录检测失败", "登录检测失败");
            info.membership = "未知".into();
            info.error = message;
            return info;
        }
    };
    account_from_nav(&payload, &source)
}

pub fn logout(home: &Path) -> Result<(), String> {
    let path = home.join("BBDown.data");
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!("删除登录凭证失败：{err}")),
    }
}

#[derive(Clone, Debug)]
pub struct QrSession {
    pub key: String,
    pub url: String,
}

pub fn generate_qr() -> Result<QrSession, String> {
    let client = http_client(Duration::from_secs(15))?;
    let response = client
        .get(QR_GENERATE_URL)
        .header("Referer", "https://www.bilibili.com/")
        .send()
        .map_err(|e| format!("获取二维码失败：{e}"))?;
    let payload: Value = response
        .json()
        .map_err(|e| format!("二维码接口返回格式无效：{e}"))?;
    if payload.get("code").and_then(Value::as_i64) != Some(0) {
        let message = payload
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("未知错误");
        return Err(format!("获取二维码失败：{message}"));
    }
    let data = payload.get("data").cloned().unwrap_or_default();
    let key = data
        .get("qrcode_key")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let url = data
        .get("url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if key.is_empty() || url.is_empty() {
        return Err("二维码数据不完整".into());
    }
    Ok(QrSession { key, url })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QrState {
    Waiting,
    Scanned,
    Success,
    Failed,
}

#[derive(Clone, Debug)]
pub struct QrPoll {
    pub state: QrState,
    pub message: String,
    /// 登录成功时返回完整的 Cookie 文本。
    pub cookies: Option<String>,
}

fn parse_set_cookie_header(raw: &str) -> Option<(String, String)> {
    let first = raw.split(';').next()?.trim();
    let (name, value) = first.split_once('=')?;
    Some((name.trim().to_string(), value.trim().to_string()))
}

pub fn poll_qr(key: &str) -> Result<QrPoll, String> {
    let client = http_client(Duration::from_secs(15))?;
    let response = client
        .get(QR_POLL_URL)
        .query(&[("qrcode_key", key)])
        .header("Referer", "https://www.bilibili.com/")
        .send()
        .map_err(|e| format!("轮询失败：{e}"))?;
    let set_cookies: Vec<String> = response
        .headers()
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok().map(str::to_string))
        .collect();
    let payload: Value = response
        .json()
        .map_err(|e| format!("轮询返回格式无效：{e}"))?;
    let data = payload.get("data").cloned().unwrap_or_default();
    let code = data.get("code").and_then(Value::as_i64).unwrap_or(-1);
    match code {
        0 => {
            let mut cookies: Vec<(String, String)> = Vec::new();
            let mut set_cookie = |name: String, value: String| {
                if let Some(existing) = cookies.iter_mut().find(|(key, _)| *key == name) {
                    existing.1 = value;
                } else {
                    cookies.push((name, value));
                }
            };
            let callback_url = data.get("url").and_then(Value::as_str).unwrap_or("");
            if let Ok(parsed) = url::Url::parse(callback_url) {
                for (name, value) in parsed.query_pairs() {
                    if COOKIE_KEYS.contains(&name.as_ref()) {
                        set_cookie(name.into_owned(), value.into_owned());
                    }
                }
            }
            // Set-Cookie 是更可靠的来源，按原顺序覆盖 URL 中的值。
            for raw in set_cookies {
                if let Some((name, value)) = parse_set_cookie_header(&raw) {
                    if COOKIE_KEYS.contains(&name.as_str()) {
                        set_cookie(name, value);
                    }
                }
            }
            let mut parts: Vec<String> = Vec::new();
            for (name, value) in cookies {
                if !value.is_empty() {
                    parts.push(format!("{name}={value}"));
                }
            }
            if !parts.iter().any(|part| part.starts_with("SESSDATA=")) {
                return Ok(QrPoll {
                    state: QrState::Failed,
                    message: "扫码已确认，但未获取到 SESSDATA，请重试".into(),
                    cookies: None,
                });
            }
            Ok(QrPoll {
                state: QrState::Success,
                message: "登录成功".into(),
                cookies: Some(parts.join("; ")),
            })
        }
        86090 => Ok(QrPoll {
            state: QrState::Scanned,
            message: "已扫码，请在手机上点击“确认登录”".into(),
            cookies: None,
        }),
        86038 => Ok(QrPoll {
            state: QrState::Failed,
            message: "二维码已过期，请重新获取".into(),
            cookies: None,
        }),
        _ => Ok(QrPoll {
            state: QrState::Waiting,
            message: "请用 B 站 App 扫码，并在手机上点击“确认登录”".into(),
            cookies: None,
        }),
    }
}

pub fn save_cookie(home: &Path, cookie: &str) -> Result<(), String> {
    let path = home.join("BBDown.data");
    let tmp = home.join("BBDown.data.tmp");
    fs::write(&tmp, cookie).map_err(|e| format!("保存登录凭证失败：{e}"))?;
    let _ = fs::remove_file(&path);
    fs::rename(&tmp, &path).map_err(|e| format!("保存登录凭证失败：{e}"))
}

fn fetch_remote_at(url: &str) -> Result<RemoteInfo, String> {
    let client = http_client(Duration::from_secs(8))?;
    let response = client
        .get(url)
        .header(
            "User-Agent",
            format!("BiliDownloader/{APP_VERSION} (+{PROJECT_URL})"),
        )
        .header(
            "Cache-Control",
            "no-store, no-cache, must-revalidate, max-age=0",
        )
        .header("Pragma", "no-cache")
        .header("Expires", "0")
        .send()
        .map_err(|e| format!("获取公告失败：{e}"))?;
    if !response.status().is_success() {
        return Err(format!("公告服务器返回 {}", response.status()));
    }
    let bytes = response.bytes().map_err(|e| format!("读取公告失败：{e}"))?;
    let text = decode_bytes(&bytes);
    parse_manifest(&text)
}

// 测速和正式检查应当对同一份清单给出一致的判断，不能把 200 错误页当作最新版本。
fn parse_manifest(text: &str) -> Result<RemoteInfo, String> {
    let info = parse_remote(text);
    if !info
        .prog_ver
        .trim_start_matches(['v', 'V'])
        .starts_with(|c: char| c.is_ascii_digit())
    {
        return Err("更新清单内容无效，请重试或切换更新通道".into());
    }
    Ok(info)
}

pub fn fetch_remote(channel: UpdateChannel, mirror_id: &str) -> Result<RemoteInfo, String> {
    fetch_remote_at(&channel.url_for_mirror(mirror_id))
        .map_err(|error| format!("{}：{error}", channel.label()))
}

#[derive(Clone, Debug)]
pub struct MirrorTestResult {
    pub id: String,
    pub label: String,
    pub latency_ms: Option<u64>,
    pub error: String,
}

/// 并行探测所有 GitHub 国内镜像，按可用延迟从低到高返回。
pub fn test_mirrors() -> Vec<MirrorTestResult> {
    let handles: Vec<_> = GITHUB_MIRRORS
        .iter()
        .copied()
        .map(|mirror| {
            std::thread::spawn(move || {
                let started = Instant::now();
                let url = mirror.manifest_url();
                match probe_mirror(&url) {
                    Ok(()) => MirrorTestResult {
                        id: mirror.id.into(),
                        label: mirror.host.into(),
                        latency_ms: Some(started.elapsed().as_millis() as u64),
                        error: String::new(),
                    },
                    Err(error) => MirrorTestResult {
                        id: mirror.id.into(),
                        label: mirror.host.into(),
                        latency_ms: None,
                        error,
                    },
                }
            })
        })
        .collect();
    let mut results: Vec<MirrorTestResult> = handles
        .into_iter()
        .filter_map(|handle| handle.join().ok())
        .collect();
    results.sort_by_key(|result| {
        (
            result.latency_ms.is_none(),
            result.latency_ms.unwrap_or(u64::MAX),
        )
    });
    results
}

fn probe_mirror(url: &str) -> Result<(), String> {
    let client = http_client(Duration::from_secs(6))?;
    let response = client
        .get(url)
        .header(
            "User-Agent",
            format!("BiliDownloader/{APP_VERSION} (+{PROJECT_URL})"),
        )
        .header(
            "Cache-Control",
            "no-store, no-cache, must-revalidate, max-age=0",
        )
        .header("Pragma", "no-cache")
        .header("Expires", "0")
        .send()
        .map_err(|e| format!("连接失败：{e}"))?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status()));
    }
    let bytes = response.bytes().map_err(|e| format!("读取失败：{e}"))?;
    parse_manifest(&decode_bytes(&bytes)).map(|_| ())
}

pub fn fetch_update_links(url: &str) -> Result<Vec<UpdateLink>, String> {
    let url = url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("updatejsonurl 只允许 http/https".into());
    }
    let client = http_client(Duration::from_secs(8))?;
    let response = client
        .get(url)
        .header(
            "Cache-Control",
            "no-store, no-cache, must-revalidate, max-age=0",
        )
        .header("Pragma", "no-cache")
        .header("Expires", "0")
        .send()
        .map_err(|e| format!("获取更新地址失败：{e}"))?;
    let bytes = response
        .bytes()
        .map_err(|e| format!("读取更新地址失败：{e}"))?;
    let text = decode_bytes(&bytes);
    let payload: Value =
        serde_json::from_str(&text).map_err(|_| "更新地址 JSON 格式无效".to_string())?;
    Ok(parse_update_links(&payload))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_checks_reject_empty_responses_and_html_error_pages() {
        for text in [
            "",
            "<html>Bad gateway</html>",
            "prog_ver=\nupdate=y",
            "prog_ver=unknown",
        ] {
            assert!(parse_manifest(text).is_err());
        }
        assert_eq!(
            parse_manifest("prog_ver=v2.4.5\r\nupdate=y")
                .unwrap()
                .prog_ver,
            "v2.4.5"
        );
    }

    #[test]
    fn membership_comes_only_from_nav_vip_fields() {
        let regular = json!({
            "code": 0,
            "message": "0",
            "data": {
                "isLogin": true,
                "mid": 42,
                "uname": "测试用户",
                "vipStatus": 0,
                "vipType": 0,
                "level_info": {"current_level": 5}
            }
        });
        let info = account_from_nav(&regular, "test");
        assert!(info.logged_in);
        assert_eq!(info.membership, "普通用户");
        assert_eq!(info.mid, "42");
        assert_eq!(info.uname, "测试用户");
        assert!(info.judgment.contains("UID 42"));
        assert!(info.lines.iter().any(|line| line == "isLogin: true"));
    }

    #[test]
    fn vip_status_and_type_must_both_be_active() {
        let vip = json!({
            "data": {
                "isLogin": true,
                "mid": 7,
                "uname": "大会员",
                "vipStatus": 1,
                "vipType": 2,
                "vip_label": {"text": "年度大会员"},
                "level_info": {"current_level": 6}
            }
        });
        let info = account_from_nav(&vip, "test");
        assert_eq!(info.membership, "大会员");
        assert_eq!(info.vip_label, "年度大会员");
    }

    #[test]
    fn missing_vip_fields_reports_unknown_instead_of_inferring() {
        let info = account_from_nav(
            &json!({"data": {"isLogin": true, "mid": 1, "uname": "n"}}),
            "test",
        );
        assert_eq!(info.membership, "未知");
    }

    #[test]
    fn failed_login_is_not_reported_as_logged_in() {
        let info = account_from_nav(
            &json!({"code": -101, "message": "账号未登录", "data": {"isLogin": false}}),
            "test",
        );
        assert!(!info.logged_in);
        assert_eq!(info.membership, "未登录");
        assert!(info.judgment.contains("未登录"));
    }

    #[test]
    fn set_cookie_parser_handles_attributes() {
        assert_eq!(
            parse_set_cookie_header("SESSDATA=abc%2Cdef; Path=/; HttpOnly"),
            Some(("SESSDATA".into(), "abc%2Cdef".into()))
        );
    }
}
