extern crate gpui_kit as gpui;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::base::Button as BaseButton;
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::{
    Icon, Sizable as _, Theme, ThemeMode, TitleBar, h_flex,
    input::{Input, InputState, Textarea, TextareaState},
    label::Label,
    spinner::Spinner,
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::*;

use crate::bbdown::{self, ProcessControl};
use crate::bili::{self, AccountInfo, QrState};
use crate::model::{
    APP_VERSION, Config, DEFAULT_DFN_PRIORITY, HistoryEntry, PROJECT_URL, QueueItem, QueueStatus,
    RemoteInfo, SUPPORT_URL, TaskResult, UpdateChannel, UpdateLink, normalize_targets,
    version_is_newer,
};
use crate::util;

const QUALITY_VALUES: &[(&str, &str)] = &[
    ("8K 超高清", "8K"),
    ("杜比视界", "杜比"),
    ("HDR 真彩", "HDR"),
    ("4K 超清", "4K"),
    ("1080P 高帧率", "1080P60"),
    ("1080P 高码率", "1080P+"),
    ("1080P 高清", "1080P"),
    ("720P 高清", "720P"),
    ("480P 清晰", "480P"),
    ("360P 流畅", "360P"),
];

/// 动效帧率上限。自动模式跟随窗口所在显示器的刷新率，设置页可固定为常用档位。
const MOTION_FPS_MIN: u32 = 24;
const MOTION_FPS_MAX: u32 = 360;
const MOTION_FPS_PRESETS: &[u32] = &[30, 60, 75, 90, 100, 120, 144, 165, 180, 240, 360];
static WINUI_MAX_FPS: AtomicU32 = AtomicU32::new(60);
/// 固定帧率且低于显示器刷新率时，才用定时器限制动画帧；自动模式始终跟随 VSync。
static WINUI_FRAME_CAP: AtomicBool = AtomicBool::new(false);
const SIDEBAR_WIDTH: f32 = 200.0;
const SIDEBAR_COLLAPSED_WIDTH: f32 = 64.0;
const NAV_ITEM_HEIGHT: f32 = 42.0;
const NAV_GAP: f32 = 4.0;
const NAV_TRANSITION_MS: u64 = 250;
const SECONDARY_NAV_WIDTH: f32 = 168.0;
const SECONDARY_ITEM_HEIGHT: f32 = 36.0;
const SECONDARY_NAV_GAP: f32 = 2.0;
const SECONDARY_TRACK_PADDING: f32 = 2.0;
const PAGE_ENTER_MS: u64 = 250;
const PAGE_ENTER_OFFSET: f32 = 24.0;
const THEME_REVEAL_EXPAND_MS: u64 = 380;
const THEME_REVEAL_FADE_MS: u64 = 180;
const NAV_PAGES: [Page; 5] = [
    Page::Home,
    Page::Download,
    Page::Login,
    Page::Settings,
    Page::About,
];

struct AccentPreset {
    id: &'static str,
    label: &'static str,
    dark: u32,
    light: u32,
}

impl AccentPreset {
    fn color(&self, dark: bool) -> Rgba {
        rgb(if dark { self.dark } else { self.light })
    }
}

const ACCENT_PRESETS: [AccentPreset; 12] = [
    AccentPreset {
        id: "blue",
        label: "青蓝",
        dark: 0x4CC2FF,
        light: 0x0A84D0,
    },
    AccentPreset {
        id: "azure",
        label: "Windows 蓝",
        dark: 0x60CDFF,
        light: 0x005FB8,
    },
    AccentPreset {
        id: "indigo",
        label: "靛蓝",
        dark: 0xA99BFF,
        light: 0x5B5BD6,
    },
    AccentPreset {
        id: "purple",
        label: "紫罗兰",
        dark: 0xC18CFF,
        light: 0x8E4EC6,
    },
    AccentPreset {
        id: "magenta",
        label: "品红",
        dark: 0xF78CD7,
        light: 0xC239B3,
    },
    AccentPreset {
        id: "pink",
        label: "玫红",
        dark: 0xFF8CA8,
        light: 0xD6336C,
    },
    AccentPreset {
        id: "red",
        label: "赤红",
        dark: 0xFF8A7A,
        light: 0xC42B1C,
    },
    AccentPreset {
        id: "orange",
        label: "橙色",
        dark: 0xFFA94D,
        light: 0xCA5010,
    },
    AccentPreset {
        id: "yellow",
        label: "琥珀",
        dark: 0xFFD166,
        light: 0x9D5D00,
    },
    AccentPreset {
        id: "green",
        label: "绿色",
        dark: 0x00CC6A,
        light: 0x0F7B0F,
    },
    AccentPreset {
        id: "teal",
        label: "青绿",
        dark: 0x4ECDC4,
        light: 0x00867D,
    },
    AccentPreset {
        id: "slate",
        label: "灰蓝",
        dark: 0xA7B4C8,
        light: 0x5B6472,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SelectKind {
    AccentSource,
    LogLevel,
    UpdateChannel,
    QualityPriority,
    FrameRate,
}

fn rgb8(r: u8, g: u8, b: u8) -> Rgba {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

fn parse_hex_color(raw: &str) -> Option<Rgba> {
    let hex = raw.trim().trim_start_matches('#');
    if hex.len() == 3 {
        let r = u8::from_str_radix(&hex[0..1].repeat(2), 16).ok()?;
        let g = u8::from_str_radix(&hex[1..2].repeat(2), 16).ok()?;
        let b = u8::from_str_radix(&hex[2..3].repeat(2), 16).ok()?;
        return Some(rgb8(r, g, b));
    }
    if hex.len() == 6 {
        let value = u32::from_str_radix(hex, 16).ok()?;
        return Some(rgb(value));
    }
    None
}

fn mix_rgba(from: Rgba, to: Rgba, amount: f32) -> Rgba {
    let amount = amount.clamp(0.0, 1.0);
    Rgba {
        r: from.r + (to.r - from.r) * amount,
        g: from.g + (to.g - from.g) * amount,
        b: from.b + (to.b - from.b) * amount,
        a: from.a + (to.a - from.a) * amount,
    }
}

fn accent_on_color(accent: Rgba) -> Rgba {
    fn linear(channel: f32) -> f32 {
        if channel <= 0.03928 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    }
    let luminance =
        0.2126 * linear(accent.r) + 0.7152 * linear(accent.g) + 0.0722 * linear(accent.b);
    if luminance > 0.42 {
        rgb(0x061B16)
    } else {
        rgb(0xFFFFFF)
    }
}

fn accent_color(cfg: &Config, dark: bool) -> Rgba {
    if cfg.accent_follow_system {
        if let Some((r, g, b)) = util::system_accent_rgb() {
            return rgb8(r, g, b);
        }
    }
    let raw = cfg.theme_color.trim();
    if raw.starts_with('#') {
        if let Some(color) = parse_hex_color(raw) {
            return color;
        }
    }
    let key = raw.to_ascii_lowercase();
    ACCENT_PRESETS
        .iter()
        .find(|preset| preset.id == key)
        .map(|preset| preset.color(dark))
        .unwrap_or_else(|| ACCENT_PRESETS[0].color(dark))
}

fn accent_name(cfg: &Config) -> String {
    if cfg.accent_follow_system {
        return "跟随 Windows".into();
    }
    let raw = cfg.theme_color.trim();
    if raw.starts_with('#') {
        return format!("自定义 {}", raw.to_ascii_uppercase());
    }
    ACCENT_PRESETS
        .iter()
        .find(|preset| preset.id.eq_ignore_ascii_case(raw))
        .map(|preset| preset.label.to_string())
        .unwrap_or_else(|| "青蓝".into())
}

fn color_distance(a: Rgba, b: Rgba) -> f32 {
    let dr = a.r - b.r;
    let dg = a.g - b.g;
    let db = a.b - b.b;
    dr * dr + dg * dg + db * db
}

fn closest_accent_preset(cfg: &Config, dark: bool) -> Option<&'static str> {
    let raw = cfg.theme_color.trim().to_ascii_lowercase();
    if !cfg.accent_follow_system && !raw.starts_with('#') {
        if let Some(preset) = ACCENT_PRESETS.iter().find(|preset| preset.id == raw) {
            return Some(preset.id);
        }
    }
    let current = accent_color(cfg, dark);
    ACCENT_PRESETS
        .iter()
        .min_by(|a, b| {
            let da =
                color_distance(current, a.color(true)).min(color_distance(current, a.color(false)));
            let db =
                color_distance(current, b.color(true)).min(color_distance(current, b.color(false)));
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|preset| preset.id)
}

fn accent_hex(color: Rgba) -> String {
    format!(
        "#{:02X}{:02X}{:02X}",
        (color.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (color.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (color.b.clamp(0.0, 1.0) * 255.0).round() as u8
    )
}

/// WinUI / Fluent 的 FastOutSlowIn 缓动：cubic-bezier(0.1, 0.9, 0.2, 1.0)。
fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, time: f32) -> f32 {
    let time = time.clamp(0.0, 1.0);
    let bezier = |a: f32, b: f32, s: f32| {
        let u = 1.0 - s;
        3.0 * u * u * s * a + 3.0 * u * s * s * b + s * s * s
    };
    let mut s = time;
    for _ in 0..8 {
        let error = bezier(x1, x2, s) - time;
        if error.abs() < 0.00001 {
            break;
        }
        let u = 1.0 - s;
        let slope = 3.0 * u * u * x1 + 6.0 * u * s * (x2 - x1) + 3.0 * s * s * (1.0 - x2);
        if slope.abs() < 0.000001 {
            break;
        }
        s = (s - error / slope).clamp(0.0, 1.0);
    }
    bezier(y1, y2, s).clamp(0.0, 1.0)
}

fn winui_ease(time: f32) -> f32 {
    cubic_bezier(0.1, 0.9, 0.2, 1.0, time)
}

/// Argus 的页面 / 导航进入曲线：cubic-bezier(0.33, 1, 0.68, 1)。
fn winui_ease_enter(time: f32) -> f32 {
    cubic_bezier(0.33, 1.0, 0.68, 1.0, time)
}

/// Argus 的控件移动 / 指示器滑动曲线：cubic-bezier(0.33, 0, 0.1, 1)。
fn winui_ease_move(time: f32) -> f32 {
    cubic_bezier(0.33, 0.0, 0.1, 1.0, time)
}

static WINUI_REDUCE_MOTION: AtomicBool = AtomicBool::new(false);

fn winui_animation(duration_ms: u64, easing: fn(f32) -> f32) -> Animation {
    let duration = if WINUI_REDUCE_MOTION.load(Ordering::Relaxed) {
        0
    } else {
        duration_ms
    };
    let mut animation = Animation::new(Duration::from_millis(duration)).with_easing(easing);
    // Argus 的动效直接跟随 VSync 的下一次帧回调。只有在用户显式选择低于显示器
    // 刷新率的固定上限时，才交给定时器节流；否则定时唤醒会与 VSync 错拍，看起来
    // 像随机抽帧。
    if WINUI_FRAME_CAP.load(Ordering::Relaxed) {
        animation = animation.with_max_fps(WINUI_MAX_FPS.load(Ordering::Relaxed) as f32);
    }
    animation
}

fn winui_color_motion() -> Animation {
    winui_animation(NAV_TRANSITION_MS, winui_ease_out)
}

fn winui_move_motion() -> Animation {
    winui_animation(NAV_TRANSITION_MS, winui_ease_move)
}

fn winui_popup_motion() -> Animation {
    winui_animation(167, winui_ease_out)
}

fn winui_ease_out(time: f32) -> f32 {
    winui_ease(time)
}

fn circle_point(center: Point<Pixels>, radius: f32, step: usize, steps: usize) -> Point<Pixels> {
    let angle = std::f32::consts::TAU * step as f32 / steps as f32;
    point(
        center.x + px(radius * angle.cos()),
        center.y + px(radius * angle.sin()),
    )
}

/// 画主题揭示动画的圆盘 / 圆环。GPUI 0.3 没有子树的通用变换，因此用
/// 自定义 canvas 绘制一个从按钮位置扩散的实心圆，覆盖层本身只做绘制。
fn circle_path(center: Point<Pixels>, radius: f32, stroke: Option<Pixels>) -> Option<gpui::Path> {
    if radius <= 0.0 {
        return None;
    }
    let steps = 96usize;
    let mut builder = match stroke {
        Some(width) => PathBuilder::stroke(width),
        None => PathBuilder::fill(),
    };
    for step in 0..=steps {
        let at = circle_point(center, radius, step, steps);
        if step == 0 {
            builder.move_to(at);
        } else {
            builder.line_to(at);
        }
    }
    builder.close();
    builder.build().ok()
}

/// 把设置里的帧率上限与当前显示器刷新率合并为实际使用的上限。
///
/// 空字符串或非法值表示自动：跟随窗口所在显示器的刷新率，并限制在
/// 24–360 fps 之间；显式数值同样限制在这个范围内，`0` 视为自动。
fn effective_motion_fps(display_hz: f32, configured: &str) -> u32 {
    if let Some(value) = configured_motion_fps(configured) {
        return value;
    }
    let display = if display_hz.is_finite() {
        display_hz
            .round()
            .clamp(MOTION_FPS_MIN as f32, MOTION_FPS_MAX as f32) as u32
    } else {
        60
    };
    display
}

/// 用户显式设置的帧率上限；空字符串、非法值或 `0` 表示自动。
fn configured_motion_fps(configured: &str) -> Option<u32> {
    match configured.trim().parse::<u32>() {
        Ok(value) if value > 0 => Some(value.clamp(MOTION_FPS_MIN, MOTION_FPS_MAX)),
        _ => None,
    }
}

/// Argus 的页面进入计时方式：切换页面时立即把内容放到起始位移，等切换后的
/// 第一帧真正呈现后再开始计时，避免快速连点时动画在重建页面的那一帧里被消耗掉。
#[derive(Clone, Copy)]
struct EntranceClock {
    pending: bool,
    scheduled: bool,
    /// 每次真正开始进入动画时递增，作为 GPUI 动画元素的新 key。
    epoch: u64,
}

impl EntranceClock {
    fn new() -> Self {
        Self {
            pending: false,
            scheduled: false,
            epoch: 0,
        }
    }

    fn restart(&mut self) {
        self.pending = true;
        self.scheduled = false;
    }

    fn settle(&mut self) {
        if self.pending {
            self.pending = false;
            self.epoch = self.epoch.wrapping_add(1);
        }
        self.scheduled = false;
    }

    /// 首帧绘制完成后启动进入动画；之后的帧由 GPUI 的动画元素按帧率上限调度，
    /// 不再重建页面，也不会绕过用户设置的帧率上限。
    fn begin(&mut self) {
        if self.pending {
            self.pending = false;
            self.epoch = self.epoch.wrapping_add(1);
        }
    }
}

/// 页面 / 二级内容的进入动画：待启动时先以起始位移绘制一帧；首帧呈现后，
/// 用新的动画 key 交给 GPUI 缓存的动画元素播放剩余 250ms。
fn entrance_animated(base: Div, prefix: &str, clock: &EntranceClock) -> AnyElement {
    let base = base.relative();
    if clock.pending {
        if WINUI_REDUCE_MOTION.load(Ordering::Relaxed) {
            return base.into_any_element();
        }
        return base.top(px(PAGE_ENTER_OFFSET)).into_any_element();
    }
    base.with_animation(
        SharedString::from(format!("{prefix}-{}", clock.epoch)),
        winui_animation(PAGE_ENTER_MS, winui_ease_enter),
        |this, delta| this.top(px((1.0 - delta) * PAGE_ENTER_OFFSET)),
    )
    .into_any_element()
}

/// 复用 Argus 的图标动作集合：整枚图标只做缩放、旋转与位移，动作结束后回到
/// 无变换的静止图标，不改变布局，也不循环播放。
#[derive(Clone, Copy, Debug, PartialEq)]
enum IconMotion {
    Spin(f32),
    Swing(f32),
    Nudge(f32, f32),
    Pop,
}

fn icon_there_and_back(t: f32) -> f32 {
    (std::f32::consts::PI * winui_ease_enter(t.clamp(0.0, 1.0))).sin()
}

impl IconMotion {
    fn of(icon: IconName) -> Self {
        match icon {
            // 齿轮六等分：转 60° 后落回自身形状。
            IconName::Settings => Self::Spin(-60.0),
            IconName::RefreshCw => Self::Spin(-360.0),
            IconName::Download
            | IconName::FileDown
            | IconName::HardDriveDownload
            | IconName::ArrowDown
            | IconName::ChevronDown => Self::Nudge(0.0, 2.0),
            IconName::ListVideo => Self::Nudge(2.0, 0.0),
            IconName::FolderOpen | IconName::Palette => Self::Swing(-10.0),
            IconName::ArrowUp | IconName::ChevronUp => Self::Nudge(0.0, -2.0),
            IconName::ExternalLink => Self::Nudge(1.5, -1.5),
            IconName::Sun | IconName::Moon => Self::Swing(180.0),
            IconName::Trash => Self::Swing(-10.0),
            _ => Self::Pop,
        }
    }

    fn duration(self) -> Duration {
        Duration::from_millis(match self {
            Self::Spin(degrees) if degrees.abs() >= 180.0 => 620,
            Self::Spin(_) => 420,
            Self::Swing(_) => 460,
            Self::Nudge(..) => 420,
            Self::Pop => 320,
        })
    }

    fn played(self, since: Option<Instant>, now: Instant) -> Option<f32> {
        let t = now.saturating_duration_since(since?).as_secs_f32() / self.duration().as_secs_f32();
        (t < 1.0).then_some(t.max(0.0))
    }

    fn pose(self, t: f32) -> IconPose {
        if t >= 1.0 {
            return IconPose::REST;
        }
        let t = t.max(0.0);
        match self {
            Self::Spin(degrees) => IconPose {
                turn: degrees.to_radians() * (1.0 - winui_ease_move(t)),
                ..IconPose::REST
            },
            Self::Swing(degrees) => IconPose {
                turn: degrees.to_radians() * icon_there_and_back(t),
                ..IconPose::REST
            },
            Self::Nudge(x, y) => {
                let far = icon_there_and_back(t);
                IconPose {
                    shift: (x * far, y * far),
                    ..IconPose::REST
                }
            }
            Self::Pop => {
                let scale = 1.0 + 0.14 * icon_there_and_back(t);
                IconPose {
                    scale: (scale, scale),
                    ..IconPose::REST
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct IconPose {
    scale: (f32, f32),
    /// 顺时针弧度。
    turn: f32,
    shift: (f32, f32),
}

impl IconPose {
    const REST: Self = Self {
        scale: (1.0, 1.0),
        turn: 0.0,
        shift: (0.0, 0.0),
    };

    fn transformation(self) -> Transformation {
        Transformation::scale(size(self.scale.0, self.scale.1))
            .with_rotation(radians(self.turn))
            .with_translation(point(px(self.shift.0), px(self.shift.1)))
    }
}

/// 某个控件图标当前这一次动作：动作序号让每段动画拿到新的 key，`since`
/// 让重绘时按动作自己的时钟继续，而不是被 GPUI 的动画状态重置。
#[derive(Clone, Copy, Default)]
struct IconPlay {
    plays: u64,
    since: Option<Instant>,
}

impl IconPlay {
    fn trigger(&mut self) {
        self.plays = self.plays.wrapping_add(1);
        self.since = Some(Instant::now());
    }

    fn motion(self, icon: IconName) -> Option<(IconMotion, Instant, u64)> {
        if WINUI_REDUCE_MOTION.load(Ordering::Relaxed) {
            return None;
        }
        let since = self.since?;
        let motion = IconMotion::of(icon);
        motion
            .played(Some(since), Instant::now())
            .map(|_| (motion, since, self.plays))
    }
}

#[derive(Clone, Copy)]
struct Palette {
    dark: bool,
    bg: Rgba,
    card: Rgba,
    card_alt: Rgba,
    input: Rgba,
    stroke: Rgba,
    ink: Rgba,
    muted: Rgba,
    faint: Rgba,
    accent: Rgba,
    on_accent: Rgba,
    cyan: Rgba,
    violet: Rgba,
    green: Rgba,
    amber: Rgba,
    pink: Rgba,
    danger: Rgba,
    hover: Rgba,
    hover_strong: Rgba,
    press: Rgba,
    layer: Rgba,
    control_checked: Rgba,
    control_face: Rgba,
    control_hover: Rgba,
    control_edge: Rgba,
    on_danger: Rgba,
    selected: Rgba,
    transparent: Rgba,
}

impl Palette {
    fn for_mode(dark: bool, accent: Rgba) -> Self {
        let mut palette = if dark {
            Self {
                dark: true,
                bg: rgb(0x191a1e),
                card: rgb(0x23252b),
                card_alt: rgb(0x2a2d34),
                input: rgb(0x1d1f24),
                stroke: rgba(0xffffff12),
                ink: rgb(0xf1f2f6),
                muted: rgb(0xa9adbb),
                faint: rgb(0x727689),
                accent: rgb(0x4cc2ff),
                on_accent: rgb(0x00213b),
                cyan: rgb(0x46cff4),
                violet: rgb(0x9b8cff),
                green: rgb(0x4fd18b),
                amber: rgb(0xf4b446),
                pink: rgb(0xff7aa8),
                danger: rgb(0xff6a5c),
                hover: rgba(0xffffff0b),
                hover_strong: rgba(0xffffff14),
                press: rgba(0xffffff08),
                layer: rgba(0xffffff09),
                control_checked: rgba(0xffffff1f),
                control_face: rgba(0xffffff0f),
                control_hover: rgba(0xffffff16),
                control_edge: rgba(0xffffff0e),
                on_danger: rgb(0x2a0400),
                selected: rgba(0x4cc2ff24),
                transparent: rgba(0x00000000),
            }
        } else {
            Self {
                dark: false,
                bg: rgb(0xf3f3f3),
                card: rgb(0xffffff),
                card_alt: rgb(0xf7f8fa),
                input: rgb(0xffffff),
                stroke: rgba(0x00000014),
                ink: rgb(0x1b1c22),
                muted: rgb(0x5b5f6d),
                faint: rgb(0x8e92a0),
                accent: rgb(0x0067c0),
                on_accent: rgb(0xffffff),
                cyan: rgb(0x0a8bbd),
                violet: rgb(0x6a52ec),
                green: rgb(0x1f9d55),
                amber: rgb(0xc27a00),
                pink: rgb(0xd6336c),
                danger: rgb(0xc42b1c),
                hover: rgba(0x0000000a),
                hover_strong: rgba(0x0000000f),
                press: rgba(0x00000012),
                layer: rgba(0xffffff80),
                control_checked: rgb(0xffffff),
                control_face: rgb(0xffffff).opacity(0.72),
                control_hover: rgb(0xfafafa).opacity(0.55),
                control_edge: rgba(0x00000012),
                on_danger: rgb(0xffffff),
                selected: rgba(0x0067c01c),
                transparent: rgba(0x00000000),
            }
        };
        palette.accent = accent;
        palette.cyan = accent;
        palette.on_accent = accent_on_color(accent);
        palette.selected = accent.opacity(if dark { 0.18 } else { 0.14 });
        palette
    }
}

thread_local! {
    /// 自绘 Argus 风格控件在构建时需要读取当前强调色主题；由 AppView::render 每帧写入。
    static CURRENT_PALETTE: Cell<Option<Palette>> = const { Cell::new(None) };
    /// `Label::new` 默认用调用点作为元素 ID；本应用大量 Label 通过同一个 `txt()`
    /// 或循环创建，会让调试版的无障碍树出现重复节点。每帧按渲染顺序分配唯一 ID。
    static LABEL_SEQ: Cell<u64> = const { Cell::new(0) };
}

fn set_current_palette(palette: Palette) {
    CURRENT_PALETTE.with(|slot| slot.set(Some(palette)));
}

fn ui_palette() -> Palette {
    CURRENT_PALETTE
        .with(|slot| slot.get())
        .unwrap_or_else(|| Palette::for_mode(true, rgb(0x4cc2ff)))
}

fn reset_label_ids() {
    LABEL_SEQ.with(|slot| slot.set(0));
}

fn next_label_id() -> ElementId {
    fn label_base() -> SharedString {
        static LABEL_BASE: OnceLock<SharedString> = OnceLock::new();
        LABEL_BASE
            .get_or_init(|| SharedString::from("ui-label"))
            .clone()
    }

    let sequence = LABEL_SEQ.with(|slot| {
        let value = slot.get();
        slot.set(value.wrapping_add(1));
        value
    });
    ElementId::NamedInteger(label_base(), sequence)
}

#[derive(Clone, Copy)]
struct ThemeReveal {
    started: Instant,
    origin: Point<Pixels>,
    target_dark: bool,
    target_bg: Rgba,
    target_accent: Rgba,
    switched: bool,
    fade_started: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ButtonTone {
    Plain,
    Primary,
    Danger,
    Ghost,
}

/// Argus 风格按钮：32px（small 24px）、4px 圆角、描边与底部控制边，
/// hover / active 立即切换，不引入额外弹簧或定时器延迟。
#[derive(IntoElement)]
struct Button {
    id: SharedString,
    label: Option<SharedString>,
    icon: Option<IconName>,
    tone: ButtonTone,
    outline: bool,
    small: bool,
    loading: bool,
    loading_icon: Option<IconName>,
    disabled: bool,
    tooltip: Option<SharedString>,
    accessibility_label: Option<SharedString>,
    w_full: bool,
    on_click: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
}

impl Button {
    fn new(id: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: None,
            icon: None,
            tone: ButtonTone::Plain,
            outline: false,
            small: false,
            loading: false,
            loading_icon: None,
            disabled: false,
            tooltip: None,
            accessibility_label: None,
            w_full: false,
            on_click: None,
        }
    }

    fn primary(mut self) -> Self {
        self.tone = ButtonTone::Primary;
        self
    }

    fn danger(mut self) -> Self {
        self.tone = ButtonTone::Danger;
        self
    }

    fn ghost(mut self) -> Self {
        self.tone = ButtonTone::Ghost;
        self
    }

    fn outline(mut self) -> Self {
        self.outline = true;
        self
    }

    fn small(mut self) -> Self {
        self.small = true;
        self
    }

    fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    fn loading_icon(mut self, icon: IconName) -> Self {
        self.loading_icon = Some(icon);
        self
    }

    fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.accessibility_label = Some(label.into());
        self
    }

    fn w_full(mut self) -> Self {
        self.w_full = true;
        self
    }

    fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let Button {
            id,
            label,
            icon,
            tone,
            outline,
            small,
            loading,
            loading_icon,
            disabled,
            tooltip,
            accessibility_label,
            w_full,
            on_click,
        } = self;
        let p = ui_palette();
        let height = if small { 24.0 } else { 32.0 };
        let interactive = !disabled && !loading;
        let icon_only = label.is_none() && icon.is_some() && !loading;
        let (bg, fg, border) = match tone {
            ButtonTone::Primary => (p.accent, p.on_accent, p.transparent),
            ButtonTone::Danger if outline => (p.control_face, p.danger, p.danger.opacity(0.45)),
            ButtonTone::Danger => (p.danger, p.on_danger, p.transparent),
            ButtonTone::Ghost => (p.transparent, p.ink, p.transparent),
            ButtonTone::Plain => (p.control_face, p.ink, p.stroke),
        };
        let hover_bg = match tone {
            ButtonTone::Plain => p.control_hover,
            ButtonTone::Ghost => p.hover,
            ButtonTone::Primary => mix_rgba(
                p.accent,
                if p.dark { rgb(0xffffff) } else { rgb(0x000000) },
                if p.dark { 0.14 } else { 0.10 },
            ),
            ButtonTone::Danger if outline => p.danger.opacity(0.12),
            ButtonTone::Danger => mix_rgba(
                p.danger,
                if p.dark { rgb(0xffffff) } else { rgb(0x000000) },
                if p.dark { 0.12 } else { 0.08 },
            ),
        };
        let active_bg = match tone {
            ButtonTone::Primary => p.accent.opacity(0.9),
            ButtonTone::Danger if outline => p.danger.opacity(0.20),
            ButtonTone::Danger => p.danger.opacity(0.9),
            ButtonTone::Plain | ButtonTone::Ghost => p.press,
        };
        let active_fg = match tone {
            ButtonTone::Plain | ButtonTone::Ghost => p.muted,
            _ => fg,
        };

        let mut base = BaseButton::new(ElementId::Name(id))
            .relative()
            .h(px(height))
            .flex_shrink_0()
            .gap(px(6.))
            .rounded(px(4.))
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_color(fg)
            .text_size(px(13.))
            .whitespace_nowrap()
            .disabled(!interactive);
        if w_full {
            base = base.w_full();
        } else if icon_only {
            base = base.w(px(height));
        } else {
            base = base.px(px(if small { 8.0 } else { 12.0 }));
        }
        if disabled {
            base = base.opacity(0.5).cursor_not_allowed();
        } else if loading {
            base = base.cursor_not_allowed();
        } else {
            base = base
                .cursor_pointer()
                .hover(move |style| style.bg(hover_bg))
                .active(move |style| style.bg(active_bg).text_color(active_fg));
        }
        if matches!(tone, ButtonTone::Plain) {
            base = base.child(
                div()
                    .absolute()
                    .left(px(0.))
                    .right(px(0.))
                    .bottom(px(0.))
                    .h(px(1.))
                    .bg(p.control_edge),
            );
        }

        let announced = accessibility_label
            .or_else(|| label.clone())
            .or_else(|| tooltip.clone());
        if let Some(tip) = tooltip {
            base = base.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx));
        }
        if let Some(name) = announced {
            base = base.accessibility_label(name);
        }
        if loading {
            base = base.child(
                Spinner::new()
                    .icon(Icon::new(loading_icon.unwrap_or(IconName::LoaderCircle)))
                    .color(fg.into())
                    .with_size(px(if small { 14.0 } else { 16.0 })),
            );
        } else if let Some(icon_name) = icon {
            base = base.child(
                Icon::new(icon_name)
                    .with_size(px(if small { 14.0 } else { 16.0 }))
                    .text_color(fg),
            );
        }
        if let Some(label) = label {
            base = base.child(label);
        }
        if let Some(handler) = on_click {
            if interactive {
                base = base.on_click(move |event, window, cx| handler(event, window, cx));
            }
        }
        base.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }
}

/// Argus 风格开关：40×20，开启时强调色填充；拇指在 167ms 内按 Fluent
/// move 曲线滑动，并随 hover / active 轻微放大。位移由 gpui-base 的
/// `transition` 驱动，直接跟随 VSync。
#[derive(IntoElement)]
struct Switch {
    id: SharedString,
    checked: bool,
    disabled: bool,
    on_change: Option<Rc<dyn Fn(&bool, &mut Window, &mut App)>>,
}

impl Switch {
    fn new(id: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            checked: false,
            disabled: false,
            on_change: None,
        }
    }

    fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = ui_palette();
        let group = SharedString::from(format!("winui-switch-{}", self.id));
        let offset = gpui_kit::base::motion::transition(
            (ElementId::Name(self.id.clone()), "thumb"),
            if self.checked { 20f32 } else { 0f32 },
            gpui_kit::base::motion::Transition::new(Duration::from_millis(167))
                .ease(winui_ease_move),
            window,
            cx,
        );
        let accent_hover = mix_rgba(
            p.accent,
            if p.dark { rgb(0xffffff) } else { rgb(0x000000) },
            if p.dark { 0.12 } else { 0.08 },
        );
        let mut button = BaseButton::new(ElementId::Name(self.id.clone()))
            .group(group.clone())
            .role(Role::Switch)
            .relative()
            .w(px(40.))
            .h(px(20.))
            .flex_shrink_0()
            .rounded(px(10.))
            .border_1()
            .border_color(if self.checked { p.accent } else { p.muted })
            .bg(if self.checked {
                p.accent
            } else {
                p.transparent
            })
            .opacity(if self.disabled { 0.5 } else { 1.0 })
            .disabled(self.disabled);
        if self.checked && !self.disabled {
            button = button
                .cursor_pointer()
                .hover(move |style| style.bg(accent_hover));
        } else if self.disabled {
            button = button.cursor_not_allowed();
        } else {
            button = button.cursor_pointer();
        }
        let thumb_color = if self.checked { p.on_accent } else { p.muted };
        button = button.child(
            div()
                .absolute()
                .top(px(0.))
                .bottom(px(0.))
                .left(px(offset))
                .w(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .id("switch-thumb")
                        .size(px(12.))
                        .rounded_full()
                        .bg(thumb_color)
                        .group_hover(group.clone(), |style| style.size(px(14.)))
                        .group_active(group, |style| style.w(px(17.)).h(px(14.))),
                ),
        );
        if let Some(handler) = self.on_change {
            let next = !self.checked;
            button = button.on_click(move |_, window, cx| {
                handler(&next, window, cx);
            });
        }
        button.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Home,
    Download,
    Login,
    Settings,
    About,
}

impl Page {
    fn label(self) -> &'static str {
        match self {
            Self::Home => "首页",
            Self::Download => "下载",
            Self::Login => "登录",
            Self::Settings => "设置",
            Self::About => "关于",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::Home => IconName::House,
            Self::Download => IconName::Download,
            Self::Login => IconName::UserRound,
            Self::Settings => IconName::Settings,
            Self::About => IconName::Info,
        }
    }

    fn from_key(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "home" => Some(Self::Home),
            "download" | "queue" => Some(Self::Download),
            "login" => Some(Self::Login),
            "settings" => Some(Self::Settings),
            "about" => Some(Self::About),
            _ => None,
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Home => 0,
            Self::Download => 1,
            Self::Login => 2,
            Self::Settings => 3,
            Self::About => 4,
        }
    }

    fn from_index(index: usize) -> Self {
        NAV_PAGES.get(index).copied().unwrap_or(Self::Home)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PageMode {
    All,
    Specific,
    Last,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingsSection {
    Paths,
    Download,
    Network,
    Credentials,
}

impl SettingsSection {
    const ALL: [Self; 4] = [
        Self::Paths,
        Self::Download,
        Self::Network,
        Self::Credentials,
    ];

    fn icon(self) -> IconName {
        match self {
            Self::Paths => IconName::FolderOpen,
            Self::Download => IconName::HardDriveDownload,
            Self::Network => IconName::Globe,
            Self::Credentials => IconName::Palette,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Paths => "路径与工具",
            Self::Download => "下载与处理",
            Self::Network => "网络与接口",
            Self::Credentials => "凭证与外观",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Paths => 0,
            Self::Download => 1,
            Self::Network => 2,
            Self::Credentials => 3,
        }
    }

    fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::Paths)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DownloadTab {
    Single,
    Queue,
}

impl DownloadTab {
    const ALL: [Self; 2] = [Self::Single, Self::Queue];

    fn icon(self) -> IconName {
        match self {
            Self::Single => IconName::FileDown,
            Self::Queue => IconName::ListVideo,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Single => "单个下载",
            Self::Queue => "下载队列",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Single => 0,
            Self::Queue => 1,
        }
    }

    fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::Single)
    }
}

struct NavMotion<const N: usize> {
    prefix: &'static str,
    from: usize,
    to: usize,
    serial: u64,
    started: Instant,
    icons: [IconPlay; N],
}

impl<const N: usize> NavMotion<N> {
    fn new(prefix: &'static str, index: usize) -> Self {
        Self {
            prefix,
            from: index,
            to: index,
            serial: 0,
            started: Instant::now(),
            icons: [IconPlay::default(); N],
        }
    }

    fn select(&mut self, index: usize) {
        self.from = self.to;
        self.to = index;
        self.serial = self.serial.wrapping_add(1);
        self.started = Instant::now();
        self.icons[index].trigger();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingField {
    WorkDir,
    OutputDir,
    Ffmpeg,
    Aria2c,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClipboardTarget {
    Url,
    Queue,
}

struct RemotePayload {
    info: RemoteInfo,
    links: Vec<UpdateLink>,
    links_error: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UpdateDialogKind {
    Optional,
    Forced,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct UpdateStatus {
    available: bool,
    forced: bool,
}

#[derive(Default)]
struct RequestSequence {
    current: u64,
}

impl RequestSequence {
    fn begin(&mut self) -> u64 {
        self.current = self.current.wrapping_add(1);
        self.current
    }

    /// 使所有在途请求失效，直到下一次 begin 分配新编号。
    fn cancel(&mut self) {
        self.current = self.current.wrapping_add(1);
    }

    fn is_current(&self, serial: u64) -> bool {
        serial == self.current
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum StartupState {
    Checking,
    Ready,
    Failed(String),
}

fn update_status(remote: &RemoteInfo, current: &str) -> UpdateStatus {
    let available =
        !remote.prog_ver.trim().is_empty() && version_is_newer(&remote.prog_ver, current);
    let forced = available && remote.update.trim().eq_ignore_ascii_case("y");
    UpdateStatus { available, forced }
}

fn queue_update_dialog(
    status: UpdateStatus,
    manual: bool,
    forced_shown: &mut bool,
    optional_shown: &mut bool,
) -> Option<UpdateDialogKind> {
    if status.forced {
        if manual || !*forced_shown {
            *forced_shown = true;
            return Some(UpdateDialogKind::Forced);
        }
    } else if status.available && (manual || !*optional_shown) {
        *optional_shown = true;
        return Some(UpdateDialogKind::Optional);
    }
    None
}

fn should_load_update_links(remote: &RemoteInfo, current: &str) -> bool {
    update_status(remote, current).available && !remote.update_json_url.trim().is_empty()
}

fn load_update_links(
    remote: &RemoteInfo,
    channel: UpdateChannel,
    mirror_id: &str,
) -> (Vec<UpdateLink>, String) {
    if !should_load_update_links(remote, APP_VERSION) {
        return (Vec::new(), String::new());
    }
    let url = channel.mirror_url(mirror_id, &remote.update_json_url);
    match bili::fetch_update_links(&url) {
        Ok(links) => (links, String::new()),
        Err(error) => (Vec::new(), error),
    }
}

fn mock_update_from_args() -> Option<Result<RemoteInfo, String>> {
    let mode = cli_values("--mock-update")
        .last()
        .map(|value| value.to_ascii_lowercase())?;
    let (version, flag) = match mode.as_str() {
        "optional" => ("9.9.9".to_string(), "n".to_string()),
        "forced" => ("9.9.9".to_string(), "y".to_string()),
        "latest" => (APP_VERSION.to_string(), "y".to_string()),
        "failed" | "offline" | "error" => {
            return Some(Err("无法连接更新服务器，请检查网络连接".into()));
        }
        _ => return None,
    };
    Some(Ok(RemoteInfo {
        ad: "模拟公告：用于验证更新检测与强制更新流程。".into(),
        log: "模拟更新日志\n1. 验证版本判断\n2. 验证可选更新与强制更新弹窗".into(),
        prog_ver: version,
        update: flag,
        url: PROJECT_URL.into(),
        // 模拟模式仍读取真实更新渠道 JSON，便于验证弹窗中的渠道展示。
        update_json_url: "https://api2.nzs233.xyz/update-links.json".into(),
        fetched: true,
        error: String::new(),
    }))
}

enum UiEvent {
    DownloadLog {
        index: usize,
        line: String,
    },
    DownloadProgress {
        index: usize,
        percent: u8,
    },
    DownloadDone {
        index: usize,
        result: TaskResult,
    },
    LoginQr {
        generation: u64,
        state: QrState,
        url: String,
        message: String,
    },
    LoginChecked {
        serial: u64,
        account: AccountInfo,
    },
    Remote {
        serial: u64,
        result: Result<RemotePayload, String>,
        manual: bool,
    },
    MirrorTested {
        serial: u64,
        results: Vec<bili::MirrorTestResult>,
        fetch_after: bool,
        confirm_before_fetch: bool,
    },
    PortableReady {
        result: Result<(), String>,
    },
    PickedSetting {
        field: SettingField,
        path: PathBuf,
    },
    Clipboard {
        target: ClipboardTarget,
        text: String,
    },
}

pub struct AppView {
    home: PathBuf,
    config: Config,
    page: Page,
    nav: NavMotion<{ NAV_PAGES.len() }>,
    page_enter: EntranceClock,
    nav_hovered: Option<usize>,
    nav_hover_bounds: [Rc<RefCell<Option<Bounds<Pixels>>>>; NAV_PAGES.len()],
    settings_section: SettingsSection,
    settings_nav: NavMotion<{ SettingsSection::ALL.len() }>,
    settings_enter: EntranceClock,
    download_tab: DownloadTab,
    download_nav: NavMotion<{ DownloadTab::ALL.len() }>,
    download_enter: EntranceClock,
    open_select: Option<SelectKind>,
    select_popup_serial: u64,
    accent_select_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    log_select_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    update_channel_select_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    dfn_priority_select_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    fps_select_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    dark: bool,
    display_hz: f32,
    theme_reveal: Option<ThemeReveal>,
    #[allow(dead_code)]
    display_observer: Option<Subscription>,
    sidebar_from: f32,
    sidebar_to: f32,
    sidebar_serial: u64,
    // 队列与下载
    queue: Vec<QueueItem>,
    next_id: u64,
    queue_running: bool,
    queue_open_on_finish: bool,
    stopping: bool,
    active_index: Option<usize>,
    active_control: Option<ProcessControl>,
    active_progress: u8,
    progress_from: f32,
    progress_to: f32,
    progress_serial: u64,
    benchmark_active: bool,
    benchmark_started: Instant,
    benchmark_frames: u64,
    benchmark_seconds: f32,
    active_logs: Vec<String>,
    status_message: String,
    toast_message: Option<String>,
    toast_error: bool,
    toast_serial: u64,
    history: Vec<HistoryEntry>,
    // 远程
    startup_state: StartupState,
    portable_ready: bool,
    remote: RemoteInfo,
    remote_loading: bool,
    remote_requests: RequestSequence,
    remote_check_hint: String,
    mirror_tests: Vec<bili::MirrorTestResult>,
    mirror_testing: bool,
    mirror_test_requests: RequestSequence,
    mirror_confirm_pending: bool,
    update_dialog: Option<UpdateDialogKind>,
    update_dialog_serial: u64,
    forced_update_shown: bool,
    optional_update_shown: bool,
    mock_update: Option<Result<RemoteInfo, String>>,
    update_links: Vec<UpdateLink>,
    update_links_error: String,
    // 登录
    account: AccountInfo,
    account_checking: bool,
    login_check_serial: u64,
    login_generation: u64,
    login_cancel: Arc<AtomicBool>,
    login_status: String,
    login_message: String,
    qr_url: String,
    show_login_json: bool,
    // 下载表单
    page_mode: PageMode,
    form_quality: String,
    form_mp3: bool,
    form_video_only: bool,
    url_input: Entity<InputState>,
    queue_input: Entity<TextareaState>,
    page_input: Entity<InputState>,
    // 设置输入
    work_input: Entity<InputState>,
    output_input: Entity<InputState>,
    ffmpeg_input: Entity<InputState>,
    aria2c_input: Entity<InputState>,
    aria2_args_input: Entity<InputState>,
    encoding_input: Entity<InputState>,
    file_pattern_input: Entity<InputState>,
    multi_pattern_input: Entity<InputState>,
    delay_input: Entity<InputState>,
    host_input: Entity<InputState>,
    ep_host_input: Entity<InputState>,
    area_input: Entity<InputState>,
    language_input: Entity<InputState>,
    ua_input: Entity<InputState>,
    upos_input: Entity<InputState>,
    cookie_input: Entity<InputState>,
    token_input: Entity<InputState>,
    // 事件
    tx: Sender<UiEvent>,
    rx: Receiver<UiEvent>,
}

fn resolve_home() -> PathBuf {
    if let Ok(path) = std::env::var("BILIDOWNLOADER_HOME") {
        let path = path.trim();
        if !path.is_empty() {
            return PathBuf::from(path);
        }
    }
    if let Some(dir) = crate::portable::data_dir() {
        return dir;
    }
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    if let Some(dir) = &exe_dir {
        if dir.join("BBDown.exe").is_file() || dir.join("gui_config.json").is_file() {
            return dir.clone();
        }
        // 开发态：可执行文件位于 target/ 或 native/dist/ 时，向上寻找仓库根目录。
        for ancestor in dir.ancestors().skip(1) {
            if ancestor.join("BBDown.exe").is_file() && ancestor.join("gui_config.json").is_file() {
                return ancestor.to_path_buf();
            }
            if ancestor.parent().is_none() {
                break;
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        if cwd.join("BBDown.exe").is_file() || cwd.join("gui_config.json").is_file() {
            return cwd;
        }
    }
    exe_dir.unwrap_or_else(|| PathBuf::from("."))
}

pub fn initial_dark() -> bool {
    Config::load(&resolve_home()).dark()
}

fn initial_page_from_args() -> Page {
    let args: Vec<String> = std::env::args().collect();
    for (index, arg) in args.iter().enumerate() {
        if arg == "--page" {
            if let Some(value) = args.get(index + 1).and_then(|value| Page::from_key(value)) {
                return value;
            }
        }
        if let Some(value) = arg.strip_prefix("--page=") {
            if let Some(page) = Page::from_key(value) {
                return page;
            }
        }
    }
    Page::Home
}

fn initial_download_tab_from_args() -> DownloadTab {
    let page_is_queue = std::env::args().enumerate().any(|(index, arg)| {
        (arg == "--page"
            && std::env::args()
                .nth(index + 1)
                .is_some_and(|value| value.eq_ignore_ascii_case("queue")))
            || arg.eq_ignore_ascii_case("--page=queue")
    });
    let explicit = cli_values("--download-tab")
        .last()
        .map(|value| value.eq_ignore_ascii_case("queue"))
        .unwrap_or(false);
    if page_is_queue || explicit {
        DownloadTab::Queue
    } else {
        DownloadTab::Single
    }
}

fn settings_section_from_args() -> SettingsSection {
    let raw = cli_values("--settings-section")
        .last()
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_default();
    match raw.as_str() {
        "download" => SettingsSection::Download,
        "network" => SettingsSection::Network,
        "credentials" | "appearance" => SettingsSection::Credentials,
        _ => SettingsSection::Paths,
    }
}

fn cli_values(name: &str) -> Vec<String> {
    let args: Vec<String> = std::env::args().collect();
    let mut values = Vec::new();
    let prefix = format!("{name}=");
    let mut index = 0;
    while index < args.len() {
        if args[index] == name {
            if let Some(value) = args.get(index + 1) {
                values.push(value.clone());
                index += 1;
            }
        } else if let Some(value) = args[index].strip_prefix(&prefix) {
            values.push(value.to_string());
        }
        index += 1;
    }
    values
}

fn cli_flag(name: &str) -> bool {
    std::env::args().any(|arg| arg == name)
}

fn benchmark_requested() -> bool {
    std::env::args().any(|arg| arg == "--frame-benchmark" || arg.starts_with("--frame-benchmark="))
}

impl AppView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let home = resolve_home();
        let mut config = Config::load(&home);
        if config.video_only {
            config.audio_only = false;
        }
        let default_work_dir = config.work_dir(&home);
        let queue = crate::model::load_queue(&home);
        let history = crate::model::load_history(&home);
        let next_id = queue.iter().map(|item| item.id).max().unwrap_or(0) + 1;
        let dark = config.dark();
        let show_login_json = config.log_level.eq_ignore_ascii_case("detail");
        let initial_page = initial_page_from_args();
        let initial_index = initial_page.index();
        let initial_section = settings_section_from_args();
        let initial_download_tab = initial_download_tab_from_args();
        let display_hz = window
            .refresh_interval(cx)
            .map(|interval| 1.0 / interval.as_secs_f32())
            .unwrap_or(60.0);
        let benchmark_enabled = self::benchmark_requested();
        let benchmark_seconds = cli_values("--frame-benchmark")
            .last()
            .and_then(|value| value.parse::<f32>().ok())
            .unwrap_or(3.0)
            .clamp(0.5, 30.0);

        let url_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("粘贴 B 站链接；支持 BV / av / ep / ss 号与 b23.tv 短链")
        });
        let queue_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("每行一个链接或 BV / av / ep / ss 号，可一次粘贴多个")
                .auto_grow(2, 4)
        });
        let page_input = cx.new(|cx| InputState::new(window, cx).placeholder("如 1,3-5 或 8"));

        let work_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(format!("留空：{}", default_work_dir.display()))
                .default_value(config.work_dir.clone())
        });
        let output_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("留空：与下载目录相同")
                .default_value(config.output_dir.clone())
        });
        let ffmpeg_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("留空：自动使用内置或程序目录 ffmpeg.exe")
                .default_value(config.ffmpeg_path.clone())
        });
        let aria2c_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("留空：自动使用内置或程序目录 aria2c.exe")
                .default_value(config.aria2c_path.clone())
        });
        let aria2_args_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("-x16 -s16 -j16 -k5M")
                .default_value(config.aria2c_args.clone())
        });
        let encoding_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("hevc,avc,av1")
                .default_value(config.encoding_priority.clone())
        });
        let file_pattern_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("<videoTitle>")
                .default_value(config.file_pattern.clone())
        });
        let multi_pattern_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("默认 <videoTitle>/[P<pageNumberWithZero>]<pageTitle>")
                .default_value(config.multi_file_pattern.clone())
        });
        let delay_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("0")
                .default_value(config.delay_per_page.clone())
        });
        let host_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://api.bilibili.com")
                .default_value(config.host.clone())
        });
        let ep_host_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://api.bilibili.com")
                .default_value(config.ep_host.clone())
        });
        let area_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("例如 hk")
                .default_value(config.area.clone())
        });
        let language_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("例如 zh-Hans")
                .default_value(config.language.clone())
        });
        let ua_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("留空使用 BBDown 默认 UA")
                .default_value(config.user_agent.clone())
        });
        let upos_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://upos-sz-mirrorcos.bilivideo.com")
                .default_value(config.upos_host.clone())
        });
        let cookie_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("SESSDATA=...; bili_jct=...")
                .default_value(config.cookie.clone())
                .masked(true)
        });
        let token_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("可选：Access Token")
                .default_value(config.access_token.clone())
                .masked(true)
        });

        let (tx, rx) = mpsc::channel();
        let sidebar_width = if config.sidebar_collapsed {
            SIDEBAR_COLLAPSED_WIDTH
        } else {
            SIDEBAR_WIDTH
        };
        let mut view = Self {
            home,
            config,
            page: initial_page,
            nav: NavMotion::new("nav", initial_index),
            page_enter: EntranceClock::new(),
            nav_hovered: None,
            nav_hover_bounds: std::array::from_fn(|_| Rc::new(RefCell::new(None))),
            settings_section: initial_section,
            settings_nav: NavMotion::new("settings-nav", initial_section.index()),
            settings_enter: EntranceClock::new(),
            download_tab: initial_download_tab,
            download_nav: NavMotion::new("download-tab", initial_download_tab.index()),
            download_enter: EntranceClock::new(),
            open_select: None,
            select_popup_serial: 0,
            accent_select_bounds: Rc::new(RefCell::new(None)),
            log_select_bounds: Rc::new(RefCell::new(None)),
            update_channel_select_bounds: Rc::new(RefCell::new(None)),
            dfn_priority_select_bounds: Rc::new(RefCell::new(None)),
            fps_select_bounds: Rc::new(RefCell::new(None)),
            dark,
            display_hz,
            theme_reveal: None,
            display_observer: None,
            sidebar_from: sidebar_width,
            sidebar_to: sidebar_width,
            sidebar_serial: 0,
            queue,
            next_id,
            queue_running: false,
            queue_open_on_finish: false,
            stopping: false,
            active_index: None,
            active_control: None,
            active_progress: 0,
            progress_from: 0.0,
            progress_to: 0.0,
            progress_serial: 0,
            benchmark_active: benchmark_enabled,
            benchmark_started: Instant::now(),
            benchmark_frames: 0,
            benchmark_seconds,
            active_logs: Vec::new(),
            status_message: "就绪 · 粘贴链接开始下载".into(),
            toast_message: None,
            toast_error: false,
            toast_serial: 0,
            history,
            startup_state: StartupState::Checking,
            portable_ready: !crate::portable::requires_extraction(),
            remote: RemoteInfo::default(),
            remote_loading: false,
            remote_requests: RequestSequence::default(),
            remote_check_hint: String::new(),
            mirror_tests: Vec::new(),
            mirror_testing: false,
            mirror_test_requests: RequestSequence::default(),
            mirror_confirm_pending: false,
            update_dialog: None,
            update_dialog_serial: 0,
            forced_update_shown: false,
            optional_update_shown: false,
            mock_update: mock_update_from_args(),
            update_links: Vec::new(),
            update_links_error: String::new(),
            account: AccountInfo::default(),
            account_checking: false,
            login_check_serial: 0,
            login_generation: 0,
            login_cancel: Arc::new(AtomicBool::new(false)),
            login_status: "idle".into(),
            login_message: String::new(),
            qr_url: String::new(),
            show_login_json,
            page_mode: PageMode::All,
            form_quality: String::new(),
            form_mp3: false,
            form_video_only: false,
            url_input,
            queue_input,
            page_input,
            work_input,
            output_input,
            ffmpeg_input,
            aria2c_input,
            aria2_args_input,
            encoding_input,
            file_pattern_input,
            multi_pattern_input,
            delay_input,
            host_input,
            ep_host_input,
            area_input,
            language_input,
            ua_input,
            upos_input,
            cookie_input,
            token_input,
            tx,
            rx,
        };
        view.spawn_event_poll(window, cx);
        view.apply_component_theme(cx);
        if let Some(quality) = cli_values("--quality").last() {
            if quality.eq_ignore_ascii_case("mp3") {
                view.form_mp3 = true;
                view.form_video_only = false;
            } else {
                view.form_quality = quality.clone();
                view.form_mp3 = false;
            }
        }
        if cli_flag("--video-only") {
            view.form_video_only = true;
            view.form_mp3 = false;
        }
        for url in cli_values("--add") {
            view.add_urls(&url, false, cx);
        }
        if let Some(kind) = cli_values("--open-select").last().and_then(|value| {
            match value.to_ascii_lowercase().as_str() {
                "accent" => Some(SelectKind::AccentSource),
                "log" => Some(SelectKind::LogLevel),
                "update" => Some(SelectKind::UpdateChannel),
                "quality" => Some(SelectKind::QualityPriority),
                _ => None,
            }
        }) {
            let entity = cx.entity().downgrade();
            cx.spawn_in(window, async move |_, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(350))
                    .await;
                let _ = entity.update_in(cx, |view, _window, cx| {
                    view.open_select = Some(kind);
                    cx.notify();
                });
            })
            .detach();
        }
        // 窗口移动到其他显示器或显示属性变化时立即刷新刷新率，而不是等下一次重绘。
        let display_observer = cx.entity().downgrade();
        view.display_observer = Some(window.observe_window_display(move |window, cx| {
            let _ = display_observer.update(cx, |view, cx| {
                if let Some(interval) = window.refresh_interval(cx) {
                    let seconds = interval.as_secs_f32();
                    if seconds.is_finite() && seconds > 0.0 {
                        view.display_hz =
                            (1.0 / seconds).clamp(MOTION_FPS_MIN as f32, MOTION_FPS_MAX as f32);
                    }
                }
                cx.notify();
            });
        }));
        if benchmark_enabled {
            view.start_frame_benchmark(window, cx);
        }
        if cli_flag("--motion-tour") {
            view.start_motion_tour(window, cx);
        }
        if cli_flag("--subnav-tour") {
            view.start_subnav_tour(window, cx);
        }
        if crate::portable::requires_extraction() {
            view.start_portable_setup(cx);
        } else {
            view.begin_startup_network(cx);
        }
        view
    }

    fn start_portable_setup(&mut self, cx: &mut Context<Self>) {
        self.portable_ready = false;
        self.startup_state = StartupState::Checking;
        let tx = self.tx.clone();
        thread::spawn(move || {
            let result = crate::portable::extract_tools();
            let _ = tx.send(UiEvent::PortableReady { result });
        });
        cx.notify();
    }

    fn begin_startup_network(&mut self, cx: &mut Context<Self>) {
        if self.mock_update.is_none()
            && self.config.update_channel() == UpdateChannel::GithubMirror
            && self.config.update_mirror.trim().is_empty()
        {
            self.start_mirror_test_async(true, true, cx);
        } else {
            self.fetch_remote_async(false, cx);
        }
    }

    fn start_mirror_test_async(
        &mut self,
        fetch_after: bool,
        confirm_before_fetch: bool,
        cx: &mut Context<Self>,
    ) {
        if self.mirror_testing {
            return;
        }
        self.mirror_testing = true;
        self.mirror_confirm_pending = false;
        self.mirror_tests.clear();
        let serial = self.mirror_test_requests.begin();
        self.status_message = "正在测速 GitHub 国内镜像…".into();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let results = bili::test_mirrors();
            let _ = tx.send(UiEvent::MirrorTested {
                serial,
                results,
                fetch_after,
                confirm_before_fetch,
            });
        });
        cx.notify();
    }

    fn spawn_event_poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(70))
                    .await;
                if this
                    .update_in(cx, |view, window, cx| view.drain_events(window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn busy(&self) -> bool {
        self.queue_running || self.active_index.is_some()
    }

    fn navigate_to(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page == page {
            return;
        }
        self.open_select = None;
        self.nav.select(page.index());
        self.page_enter.restart();
        self.page = page;
        cx.notify();
    }

    fn open_update_settings(&mut self, cx: &mut Context<Self>) {
        self.set_settings_section(SettingsSection::Network, cx);
        self.navigate_to(Page::Settings, cx);
    }

    fn set_download_tab(&mut self, tab: DownloadTab, cx: &mut Context<Self>) {
        if self.download_tab == tab {
            return;
        }
        self.download_nav.select(tab.index());
        self.download_enter.restart();
        self.download_tab = tab;
        cx.notify();
    }

    fn set_settings_section(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        self.open_select = None;
        if self.settings_section == section {
            cx.notify();
            return;
        }
        self.settings_nav.select(section.index());
        self.settings_enter.restart();
        self.settings_section = section;
        cx.notify();
    }

    fn go_to_download(&mut self, tab: DownloadTab, cx: &mut Context<Self>) {
        self.set_download_tab(tab, cx);
        self.navigate_to(Page::Download, cx);
    }

    fn effective_motion_fps(&self) -> u32 {
        effective_motion_fps(self.display_hz, &self.config.fps_limit)
    }

    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        let current = if self.config.sidebar_collapsed {
            SIDEBAR_COLLAPSED_WIDTH
        } else {
            SIDEBAR_WIDTH
        };
        self.config.sidebar_collapsed = !self.config.sidebar_collapsed;
        let next = if self.config.sidebar_collapsed {
            SIDEBAR_COLLAPSED_WIDTH
        } else {
            SIDEBAR_WIDTH
        };
        self.sidebar_from = current;
        self.sidebar_to = next;
        self.sidebar_serial = self.sidebar_serial.wrapping_add(1);
        self.status_message = match self.config.save(&self.home) {
            Ok(()) => {
                if self.config.sidebar_collapsed {
                    "侧栏已折叠为图标模式".into()
                } else {
                    "侧栏已展开".into()
                }
            }
            Err(error) => error,
        };
        cx.notify();
    }

    fn set_frame_rate(&mut self, value: &str, cx: &mut Context<Self>) {
        self.open_select = None;
        let next = if value == "auto" {
            String::new()
        } else {
            value.to_string()
        };
        if self.config.fps_limit == next {
            cx.notify();
            return;
        }
        self.config.fps_limit = next;
        let fps = self.effective_motion_fps();
        WINUI_MAX_FPS.store(fps, Ordering::Relaxed);
        let message = if self.config.fps_limit.is_empty() {
            format!("动效帧率已设为自动（跟随显示器 {fps} Hz）")
        } else {
            format!("动效帧率上限已设为 {fps} fps")
        };
        self.status_message = match self.config.save(&self.home) {
            Ok(()) => message,
            Err(error) => error,
        };
        cx.notify();
    }

    /// 为页面、下载子页与设置子页的进入动画安排首帧计时。
    ///
    /// 切换动作只是把时钟置为待启动；真正等新内容的那一帧画完，才在下一帧
    /// 起点开始计时。这样连续快速切换时，进入动画不会在构建页面的那一帧里
    /// 被消耗掉，视觉上不会出现“直接跳到一半”的掉帧感。
    fn schedule_entrances(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page_enter.pending && !self.page_enter.scheduled {
            self.page_enter.scheduled = true;
            let serial = self.nav.serial;
            let entity = cx.entity().downgrade();
            window.on_next_frame(move |_, cx| {
                let _ = entity.update(cx, |view, cx| {
                    if view.page_enter.pending && view.nav.serial == serial {
                        view.page_enter.begin();
                        cx.notify();
                    }
                });
            });
        }
        if self.page == Page::Settings
            && self.settings_enter.pending
            && !self.settings_enter.scheduled
        {
            self.settings_enter.scheduled = true;
            let serial = self.settings_nav.serial;
            let entity = cx.entity().downgrade();
            window.on_next_frame(move |_, cx| {
                let _ = entity.update(cx, |view, cx| {
                    if view.settings_enter.pending && view.settings_nav.serial == serial {
                        view.settings_enter.begin();
                        cx.notify();
                    }
                });
            });
        }
        if self.page == Page::Download
            && self.download_enter.pending
            && !self.download_enter.scheduled
        {
            self.download_enter.scheduled = true;
            let serial = self.download_nav.serial;
            let entity = cx.entity().downgrade();
            window.on_next_frame(move |_, cx| {
                let _ = entity.update(cx, |view, cx| {
                    if view.download_enter.pending && view.download_nav.serial == serial {
                        view.download_enter.begin();
                        cx.notify();
                    }
                });
            });
        }
    }

    fn start_frame_benchmark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.benchmark_active = true;
        self.benchmark_started = Instant::now();
        self.benchmark_frames = 0;
        self.register_frame_tick(window, cx);
        cx.notify();
    }

    fn register_frame_tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entity = cx.entity().downgrade();
        window.on_next_frame(move |window, cx| {
            let _ = entity.update(cx, |view, cx| {
                if !view.benchmark_active {
                    return;
                }
                view.benchmark_frames = view.benchmark_frames.wrapping_add(1);
                let elapsed = view.benchmark_started.elapsed();
                if elapsed.as_secs_f32() >= view.benchmark_seconds {
                    view.benchmark_active = false;
                    let fps = view.benchmark_frames as f64 / elapsed.as_secs_f64().max(0.001);
                    let target_fps = view.effective_motion_fps();
                    let payload = serde_json::json!({
                        "target_fps": target_fps,
                        "fps_mode": if view.config.fps_limit.trim().is_empty() {
                            "auto"
                        } else {
                            "fixed"
                        },
                        "display_hz": view.display_hz,
                        "frames": view.benchmark_frames,
                        "elapsed_seconds": elapsed.as_secs_f64(),
                        "fps": (fps * 100.0).round() / 100.0,
                        "vsync_limited": true,
                        "startup_ready": view.startup_state == StartupState::Ready,
                        "startup_failed": matches!(view.startup_state, StartupState::Failed(_)),
                        "portable_ready": view.portable_ready,
                    });
                    let path = view.home.join("frame_benchmark.json");
                    if let Ok(text) = serde_json::to_string_pretty(&payload) {
                        let _ = std::fs::write(&path, format!("{text}\n"));
                    }
                    view.status_message = format!("帧时钟自检完成：{fps:.1} fps");
                    cx.quit();
                } else {
                    view.register_frame_tick(window, cx);
                    cx.notify();
                }
            });
        });
    }

    fn start_motion_tour(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entity = cx.entity().downgrade();
        cx.spawn_in(window, async move |_, cx| {
            for _ in 0..20 {
                cx.background_executor()
                    .timer(Duration::from_millis(1200))
                    .await;
                let changed = entity.update_in(cx, |view, _window, cx| {
                    let next = Page::from_index((view.page.index() + 1) % NAV_PAGES.len());
                    view.navigate_to(next, cx);
                });
                if changed.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn start_subnav_tour(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entity = cx.entity().downgrade();
        cx.spawn_in(window, async move |_, cx| {
            for _ in 0..20 {
                cx.background_executor()
                    .timer(Duration::from_millis(1200))
                    .await;
                let changed = entity.update_in(cx, |view, _window, cx| match view.page {
                    Page::Download => {
                        let next = DownloadTab::from_index(
                            (view.download_tab.index() + 1) % DownloadTab::ALL.len(),
                        );
                        view.set_download_tab(next, cx);
                    }
                    Page::Settings => {
                        let next = SettingsSection::from_index(
                            (view.settings_section.index() + 1) % SettingsSection::ALL.len(),
                        );
                        view.set_settings_section(next, cx);
                    }
                    _ => {}
                });
                if changed.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn persist_queue(&self) {
        crate::model::save_queue(&self.home, &self.queue);
    }

    fn counts(&self) -> (usize, usize, usize, usize, usize) {
        let mut pending = 0;
        let mut downloading = 0;
        let mut success = 0;
        let mut failed = 0;
        let mut stopped = 0;
        for item in &self.queue {
            match item.status {
                QueueStatus::Pending => pending += 1,
                QueueStatus::Downloading => downloading += 1,
                QueueStatus::Success => success += 1,
                QueueStatus::Failed => failed += 1,
                QueueStatus::Stopped => stopped += 1,
            }
        }
        (
            self.queue.len(),
            pending,
            downloading,
            success,
            failed + stopped,
        )
    }

    fn drain_events(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut changed = false;
        while let Ok(event) = self.rx.try_recv() {
            changed = true;
            match event {
                UiEvent::DownloadLog { index, line } => {
                    if let Some(item) = self.queue.get_mut(index) {
                        if item.title.trim().is_empty() {
                            if let Some(title) = bbdown::extract_title(&line) {
                                item.title = title;
                            }
                        }
                    }
                    if self.active_index == Some(index) {
                        self.active_logs.push(line);
                        if self.active_logs.len() > 150 {
                            let overflow = self.active_logs.len() - 150;
                            self.active_logs.drain(..overflow);
                        }
                    }
                }
                UiEvent::DownloadProgress { index, percent } => {
                    if let Some(item) = self.queue.get_mut(index) {
                        item.progress = percent;
                    }
                    if self.active_index == Some(index) {
                        self.progress_from = self.progress_to;
                        self.progress_to = percent as f32;
                        self.progress_serial = self.progress_serial.wrapping_add(1);
                        self.active_progress = percent;
                    }
                }
                UiEvent::DownloadDone { index, result } => {
                    self.handle_download_done(index, result, cx);
                }
                UiEvent::LoginQr {
                    generation,
                    state,
                    url,
                    message,
                } => {
                    if generation != self.login_generation {
                        continue;
                    }
                    self.qr_url = url;
                    self.login_message = message;
                    self.login_status = match state {
                        QrState::Waiting => "waiting",
                        QrState::Scanned => "scanned",
                        QrState::Success => "success",
                        QrState::Failed => "failed",
                    }
                    .into();
                    if state == QrState::Success {
                        self.qr_url.clear();
                        self.login_message = "登录成功，正在刷新账号信息…".into();
                        self.check_login_async(cx);
                    }
                }
                UiEvent::LoginChecked { serial, account } => {
                    if serial == self.login_check_serial {
                        self.account_checking = false;
                        if account.logged_in {
                            self.login_message = "登录成功".into();
                            self.login_status = "success".into();
                            self.qr_url.clear();
                        } else if self.login_status == "success" {
                            self.login_message = account.message.clone();
                        }
                        self.status_message = account.message.clone();
                        self.account = account;
                    }
                }
                UiEvent::Remote {
                    serial,
                    result,
                    manual,
                } => {
                    self.handle_remote_result(serial, result, manual, cx);
                }
                UiEvent::MirrorTested {
                    serial,
                    results,
                    fetch_after,
                    confirm_before_fetch,
                } => {
                    if !self.mirror_test_requests.is_current(serial) {
                        continue;
                    }
                    self.mirror_testing = false;
                    self.mirror_tests = results;
                    let best = self
                        .mirror_tests
                        .iter()
                        .filter_map(|result| {
                            result
                                .latency_ms
                                .map(|latency| (latency, result.id.clone(), result.label.clone()))
                        })
                        .min_by_key(|(latency, _, _)| *latency);
                    if let Some((latency, id, label)) = best {
                        self.config.update_mirror = id;
                        if confirm_before_fetch {
                            self.mirror_confirm_pending = true;
                            self.status_message = format!(
                                "测速完成，最快镜像：{label}（{latency} ms），请确认后继续"
                            );
                        } else {
                            let save_error = self.config.save(&self.home).err();
                            self.status_message =
                                format!("已自动选择最快镜像：{label}（{latency} ms）");
                            if let Some(error) = save_error {
                                self.status_message = error;
                            }
                        }
                    } else {
                        self.status_message = "国内镜像测速均失败，请检查网络后重试".into();
                        if confirm_before_fetch {
                            self.mirror_confirm_pending = true;
                        }
                    }
                    if !confirm_before_fetch
                        && fetch_after
                        && self.config.update_channel() == UpdateChannel::GithubMirror
                    {
                        self.fetch_remote_async(false, cx);
                    }
                    cx.notify();
                }
                UiEvent::PortableReady { result } => match result {
                    Ok(()) => {
                        self.portable_ready = true;
                        self.begin_startup_network(cx);
                    }
                    Err(error) => {
                        self.portable_ready = false;
                        self.startup_state = StartupState::Failed(error);
                    }
                },
                UiEvent::PickedSetting { field, path } => {
                    let value = path.to_string_lossy().into_owned();
                    match field {
                        SettingField::WorkDir => self.work_input.update(cx, |state, cx| {
                            state.set_value(value, window, cx);
                        }),
                        SettingField::OutputDir => self.output_input.update(cx, |state, cx| {
                            state.set_value(value, window, cx);
                        }),
                        SettingField::Ffmpeg => self.ffmpeg_input.update(cx, |state, cx| {
                            state.set_value(value, window, cx);
                        }),
                        SettingField::Aria2c => self.aria2c_input.update(cx, |state, cx| {
                            state.set_value(value, window, cx);
                        }),
                    }
                    self.status_message = "已选择路径，点击「保存设置」后写入配置".into();
                }
                UiEvent::Clipboard { target, text } => {
                    if !text.is_empty() {
                        match target {
                            ClipboardTarget::Url => {
                                let single = single_target(&text);
                                self.url_input.update(cx, |state, cx| {
                                    state.set_value(single, window, cx);
                                });
                            }
                            ClipboardTarget::Queue => self.queue_input.update(cx, |state, cx| {
                                state.set_value(text, window, cx);
                            }),
                        }
                        self.status_message = "已从剪贴板粘贴".into();
                    }
                }
            }
        }
        if changed {
            cx.notify();
        }
    }

    fn check_login_async(&mut self, cx: &mut Context<Self>) {
        self.login_check_serial = self.login_check_serial.wrapping_add(1);
        let serial = self.login_check_serial;
        self.account_checking = true;
        let tx = self.tx.clone();
        let home = self.home.clone();
        let cfg = self.config.clone();
        thread::spawn(move || {
            let account = bili::check_login(&home, &cfg);
            let _ = tx.send(UiEvent::LoginChecked { serial, account });
        });
        cx.notify();
    }

    fn handle_remote_result(
        &mut self,
        serial: u64,
        result: Result<RemotePayload, String>,
        manual: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.remote_requests.is_current(serial) {
            return;
        }
        self.remote_loading = false;
        let startup_check = matches!(self.startup_state, StartupState::Checking);
        match result {
            Ok(payload) => {
                if startup_check {
                    self.startup_state = StartupState::Ready;
                }
                self.remote = payload.info;
                self.update_links = payload.links;
                self.update_links_error = payload.links_error;
                let status = update_status(&self.remote, APP_VERSION);
                if manual {
                    self.remote_check_hint = "公告已更新".into();
                }
                let dialog = queue_update_dialog(
                    status,
                    manual,
                    &mut self.forced_update_shown,
                    &mut self.optional_update_shown,
                );
                if dialog.is_some() {
                    self.update_dialog_serial = self.update_dialog_serial.wrapping_add(1);
                    self.update_dialog = dialog;
                    self.open_select = None;
                } else if manual {
                    self.remote_check_hint = "已是最新版本".into();
                }
                if manual {
                    self.status_message = self.remote_check_hint.clone();
                }
                if startup_check && !status.forced {
                    if cli_flag("--start") && !self.queue.is_empty() {
                        self.begin_queue(false, cx);
                    }
                    if cli_flag("--qr") {
                        self.start_login_async(cx);
                    }
                    self.check_login_async(cx);
                }
            }
            Err(error) => {
                self.remote = RemoteInfo {
                    ad: "暂无公告".into(),
                    error: error.clone(),
                    ..Default::default()
                };
                self.update_links.clear();
                self.update_links_error.clear();
                if startup_check {
                    self.startup_state = StartupState::Failed(error);
                    self.update_dialog = None;
                } else if manual {
                    self.remote_check_hint = format!("检查更新失败：{error}");
                    self.status_message = self.remote_check_hint.clone();
                }
            }
        }
        cx.notify();
    }

    fn fetch_remote_async(&mut self, manual: bool, cx: &mut Context<Self>) {
        let serial = self.remote_requests.begin();
        if let Some(mock) = self.mock_update.clone() {
            match mock {
                Err(error) => {
                    self.handle_remote_result(serial, Err(error), manual, cx);
                    return;
                }
                Ok(info) if should_load_update_links(&info, APP_VERSION) => {
                    self.remote_loading = true;
                    if manual {
                        self.remote_check_hint.clear();
                    }
                    let tx = self.tx.clone();
                    let channel = self.config.update_channel();
                    let mirror_id = self.config.update_mirror.clone();
                    thread::spawn(move || {
                        let (links, links_error) = load_update_links(&info, channel, &mirror_id);
                        let result = Ok(RemotePayload {
                            info,
                            links,
                            links_error,
                        });
                        let _ = tx.send(UiEvent::Remote {
                            serial,
                            result,
                            manual,
                        });
                    });
                    cx.notify();
                    return;
                }
                Ok(info) => {
                    self.handle_remote_result(
                        serial,
                        Ok(RemotePayload {
                            info,
                            links: Vec::new(),
                            links_error: String::new(),
                        }),
                        manual,
                        cx,
                    );
                    return;
                }
            }
        }
        let preferred_channel = self.config.update_channel();
        let preferred_mirror = self.config.selected_mirror().id.to_string();
        self.remote_loading = true;
        if manual {
            self.remote_check_hint.clear();
        }
        let tx = self.tx.clone();
        thread::spawn(move || {
            let result = match bili::fetch_remote(preferred_channel, &preferred_mirror) {
                Ok(info) => {
                    let (links, links_error) =
                        load_update_links(&info, preferred_channel, &preferred_mirror);
                    Ok(RemotePayload {
                        info,
                        links,
                        links_error,
                    })
                }
                Err(error) => Err(error),
            };
            let _ = tx.send(UiEvent::Remote {
                serial,
                result,
                manual,
            });
        });
        cx.notify();
    }

    fn start_login_async(&mut self, cx: &mut Context<Self>) {
        self.login_cancel.store(true, Ordering::SeqCst);
        self.login_cancel = Arc::new(AtomicBool::new(false));
        let cancel = self.login_cancel.clone();
        self.login_generation = self.login_generation.wrapping_add(1);
        let generation = self.login_generation;
        self.qr_url.clear();
        self.login_status = "loading".into();
        self.login_message = "正在获取登录二维码…".into();
        let tx = self.tx.clone();
        let home = self.home.clone();
        thread::spawn(move || {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let session = match bili::generate_qr() {
                Ok(session) => session,
                Err(error) => {
                    let _ = tx.send(UiEvent::LoginQr {
                        generation,
                        state: QrState::Failed,
                        url: String::new(),
                        message: error,
                    });
                    return;
                }
            };
            let qr_url = session.url.clone();
            let _ = tx.send(UiEvent::LoginQr {
                generation,
                state: QrState::Waiting,
                url: qr_url.clone(),
                message: "请用 B 站 App 扫码，并在手机上点击“确认登录”".into(),
            });
            let deadline = Instant::now() + Duration::from_secs(180);
            while !cancel.load(Ordering::SeqCst) && Instant::now() < deadline {
                match bili::poll_qr(&session.key) {
                    Ok(poll) => match poll.state {
                        QrState::Success => {
                            let cookie = poll.cookies.unwrap_or_default();
                            match bili::save_cookie(&home, &cookie) {
                                Ok(()) => {
                                    let _ = tx.send(UiEvent::LoginQr {
                                        generation,
                                        state: QrState::Success,
                                        url: String::new(),
                                        message: "登录成功".into(),
                                    });
                                }
                                Err(error) => {
                                    let _ = tx.send(UiEvent::LoginQr {
                                        generation,
                                        state: QrState::Failed,
                                        url: String::new(),
                                        message: error,
                                    });
                                }
                            }
                            return;
                        }
                        QrState::Failed => {
                            let _ = tx.send(UiEvent::LoginQr {
                                generation,
                                state: QrState::Failed,
                                url: String::new(),
                                message: poll.message,
                            });
                            return;
                        }
                        state => {
                            let _ = tx.send(UiEvent::LoginQr {
                                generation,
                                state,
                                url: qr_url.clone(),
                                message: poll.message,
                            });
                        }
                    },
                    Err(error) => {
                        let _ = tx.send(UiEvent::LoginQr {
                            generation,
                            state: QrState::Waiting,
                            url: qr_url.clone(),
                            message: error,
                        });
                    }
                }
                thread::sleep(Duration::from_millis(1500));
            }
            if !cancel.load(Ordering::SeqCst) {
                let _ = tx.send(UiEvent::LoginQr {
                    generation,
                    state: QrState::Failed,
                    url: String::new(),
                    message: "登录超时，请重试".into(),
                });
            }
        });
        cx.notify();
    }

    fn logout(&mut self, cx: &mut Context<Self>) {
        match bili::logout(&self.home) {
            Ok(()) => {
                self.login_cancel.store(true, Ordering::SeqCst);
                self.login_generation = self.login_generation.wrapping_add(1);
                self.login_status = "idle".into();
                self.login_message = "已退出登录".into();
                self.qr_url.clear();
                self.account = AccountInfo::default();
                self.status_message = "已退出登录".into();
                if !self.config.cookie.trim().is_empty() {
                    self.status_message = "已移除扫码凭证；设置页 Cookie 仍会生效".into();
                }
                self.check_login_async(cx);
            }
            Err(error) => {
                self.status_message = error;
                cx.notify();
            }
        }
    }

    fn paste_clipboard(&mut self, target: ClipboardTarget, cx: &mut Context<Self>) {
        let tx = self.tx.clone();
        thread::spawn(move || {
            let text = util::read_clipboard();
            let _ = tx.send(UiEvent::Clipboard { target, text });
        });
        cx.notify();
    }

    fn pick_setting(&mut self, field: SettingField, cx: &mut Context<Self>) {
        let tx = self.tx.clone();
        thread::spawn(move || {
            let picked = match field {
                SettingField::WorkDir => rfd::FileDialog::new()
                    .set_title("选择下载目录")
                    .pick_folder(),
                SettingField::OutputDir => rfd::FileDialog::new()
                    .set_title("选择下载完成后归集目录")
                    .pick_folder(),
                SettingField::Ffmpeg => rfd::FileDialog::new()
                    .set_title("选择 ffmpeg.exe")
                    .add_filter("ffmpeg", &["exe"])
                    .pick_file(),
                SettingField::Aria2c => rfd::FileDialog::new()
                    .set_title("选择 aria2c.exe")
                    .add_filter("aria2c", &["exe"])
                    .pick_file(),
            };
            if let Some(path) = picked {
                let _ = tx.send(UiEvent::PickedSetting { field, path });
            }
        });
        cx.notify();
    }

    fn queue_page(&self, cx: &Context<Self>) -> Result<String, String> {
        match self.page_mode {
            PageMode::All => Ok("ALL".into()),
            PageMode::Last => Ok("LAST".into()),
            PageMode::Specific => {
                let value = self.page_input.read(cx).value().trim().to_string();
                if value.is_empty() {
                    Err("请输入分 P 编号或范围，例如 1,3-5".into())
                } else {
                    Ok(value)
                }
            }
        }
    }

    fn add_urls(&mut self, raw: &str, start_now: bool, cx: &mut Context<Self>) -> usize {
        let page = self.queue_page(cx);
        let count = match enqueue_targets(
            &mut self.queue,
            &mut self.next_id,
            raw,
            page,
            start_now,
            |item| {
                if !self.form_mp3 || self.config.video_only {
                    item.quality = self.form_quality.clone();
                }
                item.audio_mp3 = self.form_mp3 && !self.config.video_only;
                item.video_only =
                    self.form_video_only && !item.audio_mp3 && !self.config.audio_only;
            },
        ) {
            Ok(count) => count,
            Err(error) => {
                self.status_message = error;
                return 0;
            }
        };
        self.persist_queue();
        self.status_message = format!("已加入 {count} 项到队列");
        count
    }

    fn submit_download(
        &mut self,
        from_queue_page: bool,
        start_now: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy() {
            self.status_message = "已有下载任务在运行，请先等待完成或停止".into();
            cx.notify();
            return;
        }
        let raw = if from_queue_page {
            self.queue_input.read(cx).value().to_string()
        } else {
            single_target(&self.url_input.read(cx).value())
        };
        let added = self.add_urls(&raw, start_now, cx);
        if added == 0 {
            cx.notify();
            return;
        }
        if from_queue_page {
            self.queue_input
                .update(cx, |state, cx| state.set_value("", window, cx));
        } else {
            self.url_input
                .update(cx, |state, cx| state.set_value("", window, cx));
        }
        if start_now {
            // 单个下载只启动刚插入的首项；队列页才重置并调度其他任务。
            self.start_item(0, cx);
        }
        cx.notify();
    }

    fn begin_queue(&mut self, open_on_finish: bool, cx: &mut Context<Self>) {
        if self.busy() {
            self.status_message = "已有下载任务在运行".into();
            cx.notify();
            return;
        }
        if self.queue.is_empty() {
            self.status_message = "队列为空".into();
            cx.notify();
            return;
        }
        for item in &mut self.queue {
            if item.status != QueueStatus::Success {
                item.status = QueueStatus::Pending;
                item.progress = 0;
                item.message = "等待下载".into();
            }
        }
        if !self
            .queue
            .iter()
            .any(|item| item.status == QueueStatus::Pending)
        {
            self.status_message = "队列中没有等待下载的任务".into();
            cx.notify();
            return;
        }
        self.queue_running = true;
        self.queue_open_on_finish = open_on_finish;
        self.stopping = false;
        self.persist_queue();
        self.status_message = "开始下载队列".into();
        self.start_next(cx);
    }

    fn start_next(&mut self, cx: &mut Context<Self>) {
        if !self.queue_running {
            return;
        }
        if let Some(index) = self
            .queue
            .iter()
            .position(|item| item.status == QueueStatus::Pending)
        {
            self.start_item(index, cx);
        } else {
            self.finish_queue(cx);
        }
    }

    fn start_item(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.queue.len() {
            return;
        }
        {
            let item = &mut self.queue[index];
            item.status = QueueStatus::Downloading;
            item.progress = 0;
            item.message = "准备下载".into();
            item.title.clear();
            item.output_file.clear();
            item.output_dir.clear();
        }
        let item = self.queue[index].clone();
        let home = self.home.clone();
        let cfg = self.config.clone();
        let control = ProcessControl::new();
        self.active_control = Some(control.clone());
        self.active_index = Some(index);
        self.active_progress = 0;
        self.progress_from = 0.0;
        self.progress_to = 0.0;
        self.progress_serial = self.progress_serial.wrapping_add(1);
        self.active_logs.clear();
        self.stopping = false;
        self.status_message = format!("开始下载：{}", util::trim_text(&item.url, 64));
        self.persist_queue();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let tx_log = tx.clone();
            let on_log = move |line: String| {
                let _ = tx_log.send(UiEvent::DownloadLog { index, line });
            };
            let tx_progress = tx.clone();
            let on_progress = move |percent: u8| {
                let _ = tx_progress.send(UiEvent::DownloadProgress { index, percent });
            };
            let result = bbdown::run_task(&home, &cfg, &item, &control, &on_log, &on_progress);
            let _ = tx.send(UiEvent::DownloadDone { index, result });
        });
        cx.notify();
    }

    fn handle_download_done(&mut self, index: usize, result: TaskResult, cx: &mut Context<Self>) {
        let mut url_for_history = String::new();
        if let Some(item) = self.queue.get_mut(index) {
            item.status = result.status;
            if result.status == QueueStatus::Success {
                item.progress = 100;
            }
            item.message = result.message.clone();
            if !result.output_file.is_empty() {
                item.output_file = result.output_file.clone();
            }
            if !result.output_dir.is_empty() {
                item.output_dir = result.output_dir.clone();
            }
            url_for_history = item.url.clone();
        }
        if self.active_index == Some(index) {
            self.progress_from = self.progress_to;
            self.progress_to = if result.status == QueueStatus::Success {
                100.0
            } else {
                self.progress_to
            };
            self.progress_serial = self.progress_serial.wrapping_add(1);
            self.active_index = None;
            self.active_control = None;
            self.stopping = false;
        }
        if !url_for_history.is_empty() && result.status != QueueStatus::Stopped {
            crate::model::push_history(
                &self.home,
                &mut self.history,
                &url_for_history,
                result.status == QueueStatus::Success,
            );
        }
        self.status_message = format!(
            "{} · {}",
            util::trim_text(&url_for_history, 60),
            result.message
        );
        self.persist_queue();
        if self.queue_running {
            if result.status == QueueStatus::Stopped {
                self.queue_running = false;
                self.stopping = false;
            } else {
                self.start_next(cx);
            }
        }
        cx.notify();
    }

    fn finish_queue(&mut self, cx: &mut Context<Self>) {
        self.queue_running = false;
        self.stopping = false;
        let success = self
            .queue
            .iter()
            .filter(|item| item.status == QueueStatus::Success)
            .count();
        let failed = self
            .queue
            .iter()
            .filter(|item| item.status == QueueStatus::Failed)
            .count();
        self.status_message = if failed > 0 {
            format!("队列完成：成功 {success} 项，失败 {failed} 项")
        } else {
            format!("队列完成：成功 {success} 项")
        };
        if self.queue_open_on_finish {
            if let Some(dir) = self
                .queue
                .iter()
                .rev()
                .find_map(|item| (!item.output_dir.is_empty()).then(|| item.output_dir.clone()))
            {
                let _ = util::open_dir(Path::new(&dir));
            }
            self.queue_open_on_finish = false;
        }
        self.persist_queue();
        cx.notify();
    }

    fn stop_queue(&mut self, cx: &mut Context<Self>) {
        if self.queue_running {
            for item in &mut self.queue {
                if item.status == QueueStatus::Pending {
                    item.status = QueueStatus::Stopped;
                    item.message = "队列已停止".into();
                }
            }
        }
        self.queue_running = false;
        self.queue_open_on_finish = false;
        if let Some(control) = self.active_control.clone() {
            self.stopping = true;
            control.stop();
            self.status_message = "正在停止下载，等待进程退出…".into();
        } else {
            self.stopping = false;
            self.status_message = "队列已停止".into();
        }
        self.persist_queue();
        cx.notify();
    }

    fn move_queue_item(&mut self, index: usize, delta: i32, cx: &mut Context<Self>) {
        if self.busy() || index >= self.queue.len() {
            return;
        }
        let target = index as i32 + delta;
        if target < 0 || target as usize >= self.queue.len() {
            return;
        }
        self.queue.swap(index, target as usize);
        self.persist_queue();
        cx.notify();
    }

    fn remove_queue_item(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.busy() || index >= self.queue.len() {
            return;
        }
        self.queue.remove(index);
        self.persist_queue();
        cx.notify();
    }

    fn clear_queue(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.queue.clear();
        self.persist_queue();
        self.status_message = "队列已清空".into();
        cx.notify();
    }

    fn clear_finished(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.queue
            .retain(|item| item.status != QueueStatus::Success);
        self.persist_queue();
        self.status_message = "已清除完成的任务".into();
        cx.notify();
    }

    fn clear_history(&mut self, cx: &mut Context<Self>) {
        if self.history.is_empty() {
            return;
        }
        self.history.clear();
        crate::model::save_history(&self.home, &self.history);
        self.status_message = "已清除最近记录".into();
        cx.notify();
    }

    fn open_output(&mut self, cx: &mut Context<Self>) {
        let candidate =
            self.active_index
                .and_then(|index| self.queue.get(index))
                .and_then(|item| {
                    if !item.output_file.is_empty() {
                        Some(item.output_file.clone())
                    } else if !item.output_dir.is_empty() {
                        Some(item.output_dir.clone())
                    } else {
                        None
                    }
                })
                .or_else(|| {
                    self.queue.iter().rev().find_map(|item| {
                        (!item.output_dir.is_empty()).then(|| item.output_dir.clone())
                    })
                })
                .unwrap_or_else(|| {
                    self.config
                        .output_dir(&self.home)
                        .to_string_lossy()
                        .into_owned()
                });
        let path = PathBuf::from(&candidate);
        let result = if path.is_file() {
            util::reveal_path(&path)
        } else {
            util::open_dir(&path)
        };
        match result {
            Ok(()) => self.status_message = "已打开下载位置".into(),
            Err(error) => self.status_message = error,
        }
        cx.notify();
    }

    fn show_toast(
        &mut self,
        message: impl Into<String>,
        error: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toast_message = Some(message.into());
        self.toast_error = error;
        self.toast_serial = self.toast_serial.wrapping_add(1);
        let serial = self.toast_serial;
        let entity = cx.entity().downgrade();
        cx.spawn_in(window, async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(2400))
                .await;
            let _ = entity.update_in(cx, |view, _window, cx| {
                if view.toast_serial == serial {
                    view.toast_message = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn save_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let old_cookie = self.config.cookie.clone();
        let old_token = self.config.access_token.clone();
        let get = |input: &Entity<InputState>| input.read(cx).value().trim().to_string();
        self.config.work_dir = get(&self.work_input);
        self.config.output_dir = get(&self.output_input);
        self.config.ffmpeg_path = get(&self.ffmpeg_input);
        self.config.aria2c_path = get(&self.aria2c_input);
        self.config.aria2c_args = get(&self.aria2_args_input);
        self.config.encoding_priority = get(&self.encoding_input);
        self.config.file_pattern = get(&self.file_pattern_input);
        self.config.multi_file_pattern = get(&self.multi_pattern_input);
        self.config.delay_per_page = get(&self.delay_input);
        self.config.host = get(&self.host_input);
        self.config.ep_host = get(&self.ep_host_input);
        self.config.area = get(&self.area_input);
        self.config.language = get(&self.language_input);
        self.config.user_agent = get(&self.ua_input);
        self.config.upos_host = get(&self.upos_input);
        self.config.cookie = get(&self.cookie_input);
        self.config.access_token = get(&self.token_input);
        match self.config.save(&self.home) {
            Ok(()) => {
                self.dark = self.config.dark();
                self.apply_component_theme(cx);
                self.status_message = "设置已保存".into();
                self.show_toast("设置已保存", false, window, cx);
                let credentials_changed =
                    old_cookie != self.config.cookie || old_token != self.config.access_token;
                if credentials_changed {
                    self.check_login_async(cx);
                }
            }
            Err(error) => {
                self.status_message = error.clone();
                self.show_toast(error, true, window, cx);
            }
        }
        cx.notify();
    }

    fn apply_component_theme(&mut self, cx: &mut Context<Self>) {
        let accent = accent_color(&self.config, self.dark);
        Theme::change(
            if self.dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            None,
            cx,
        );
        let primary: Hsla = accent.into();
        let hover: Hsla = mix_rgba(
            accent,
            if self.dark {
                rgb(0xFFFFFF)
            } else {
                rgb(0x000000)
            },
            if self.dark { 0.14 } else { 0.10 },
        )
        .into();
        let active: Hsla = mix_rgba(
            accent,
            if self.dark {
                rgb(0xFFFFFF)
            } else {
                rgb(0x000000)
            },
            if self.dark { 0.24 } else { 0.18 },
        )
        .into();
        let foreground: Hsla = accent_on_color(accent).into();
        Theme::update(cx, |theme| {
            theme.radius = px(4.);
            theme.radius_lg = px(8.);
            theme.primary = primary;
            theme.primary_hover = hover;
            theme.primary_active = active;
            theme.primary_foreground = foreground;
            theme.button_primary = primary;
            theme.button_primary_hover = hover;
            theme.button_primary_active = active;
            theme.button_primary_foreground = foreground;
            theme.ring = primary;
            theme.caret = primary;
            theme.selection = primary.opacity(0.32);
            theme.link = primary;
            theme.link_hover = hover;
            theme.progress_bar = primary;
            theme.tab_active_foreground = primary;
            theme.table_active_border = primary;
            theme.list_active_border = primary;
            theme.sidebar_primary = primary;
            theme.sidebar_primary_foreground = foreground;
        });
    }

    fn apply_accent_change(&mut self, cx: &mut Context<Self>) {
        self.open_select = None;
        self.apply_component_theme(cx);
        let message = match self.config.save(&self.home) {
            Ok(()) => format!(
                "强调色已应用：{} {}",
                accent_name(&self.config),
                accent_hex(accent_color(&self.config, self.dark))
            ),
            Err(error) => error,
        };
        self.status_message = message;
        cx.notify();
    }

    fn set_accent_preset(&mut self, id: &str, cx: &mut Context<Self>) {
        self.config.accent_follow_system = false;
        self.config.theme_color = id.to_string();
        self.apply_accent_change(cx);
    }

    fn set_accent_follow_system(&mut self, follow: bool, cx: &mut Context<Self>) {
        self.config.accent_follow_system = follow;
        self.apply_accent_change(cx);
    }

    fn set_log_level(&mut self, value: &str, cx: &mut Context<Self>) {
        self.config.log_level = value.to_string();
        self.show_login_json = value.eq_ignore_ascii_case("detail");
        self.open_select = None;
        let message = match self.config.save(&self.home) {
            Ok(()) => format!(
                "登录日志已切换为{}模式",
                if value == "detail" {
                    "详细"
                } else {
                    "简洁"
                }
            ),
            Err(error) => error,
        };
        self.status_message = message;
        cx.notify();
    }

    fn set_update_channel(&mut self, value: &str, cx: &mut Context<Self>) {
        let channel = UpdateChannel::from_value(value);
        self.open_select = None;
        if self.config.update_channel() == channel {
            cx.notify();
            return;
        }
        self.config.update_channel = channel.id().to_string();
        let save_error = self.config.save(&self.home).err();
        self.remote_requests.cancel();
        self.remote_loading = false;
        self.mirror_test_requests.cancel();
        self.mirror_testing = false;
        self.mirror_confirm_pending = false;
        self.remote = RemoteInfo::default();
        self.update_links.clear();
        self.update_links_error.clear();
        self.remote_check_hint.clear();
        self.update_dialog = None;
        self.status_message = format!("更新通道已切换为{}，正在重新检测", channel.label());
        if channel == UpdateChannel::GithubMirror && self.config.update_mirror.trim().is_empty() {
            self.status_message = "正在测速 GitHub 国内镜像，完成后自动选择最快镜像".into();
            self.start_mirror_test_async(true, false, cx);
            if let Some(error) = save_error {
                self.status_message = error;
            }
            cx.notify();
            return;
        }
        self.fetch_remote_async(true, cx);
        if let Some(error) = save_error {
            self.status_message = error;
        }
        cx.notify();
    }

    fn set_update_mirror(&mut self, id: &str, cx: &mut Context<Self>) {
        let mirror = crate::model::github_mirror(id);
        self.open_select = None;
        if self.config.update_mirror == mirror.id {
            cx.notify();
            return;
        }
        self.config.update_mirror = mirror.id.to_string();
        let save_error = self.config.save(&self.home).err();
        self.remote_requests.cancel();
        self.remote_loading = false;
        self.status_message = format!("已选择国内镜像：{}", mirror.host);
        if let Some(error) = save_error {
            self.status_message = error;
        }
        if self.config.update_channel() == UpdateChannel::GithubMirror {
            self.remote_check_hint.clear();
            self.update_links.clear();
            self.update_links_error.clear();
            self.update_dialog = None;
            self.fetch_remote_async(true, cx);
        }
        cx.notify();
    }

    fn select_startup_mirror(&mut self, id: &str, cx: &mut Context<Self>) {
        let mirror = crate::model::github_mirror(id);
        self.config.update_mirror = mirror.id.to_string();
        self.status_message = format!("已选择 {}，请点击确认继续", mirror.host);
        cx.notify();
    }

    fn confirm_startup_mirror(&mut self, cx: &mut Context<Self>) {
        if !self.mirror_confirm_pending {
            return;
        }
        self.mirror_confirm_pending = false;
        let save_error = self.config.save(&self.home).err();
        if let Some(error) = save_error {
            self.status_message = error;
        } else {
            self.status_message = format!("已确认国内镜像：{}", self.config.selected_mirror().host);
        }
        self.fetch_remote_async(false, cx);
        cx.notify();
    }

    fn set_quality_priority(&mut self, value: &str, cx: &mut Context<Self>) {
        let selected = if value == "auto" { "" } else { value };
        let next = if selected.trim().is_empty() {
            String::new()
        } else {
            selected.to_string()
        };
        self.open_select = None;
        if self.config.dfn_priority == next {
            cx.notify();
            return;
        }
        self.config.dfn_priority = next;
        let message = if self.config.dfn_priority.is_empty() {
            "默认清晰度已设置为自动（最高清晰度）".to_string()
        } else {
            format!("默认清晰度已设置为{}", self.config.dfn_priority.as_str())
        };
        self.status_message = match self.config.save(&self.home) {
            Ok(()) => message,
            Err(error) => error,
        };
        cx.notify();
    }

    fn restart_startup_check(&mut self, channel: UpdateChannel, cx: &mut Context<Self>) {
        self.config.update_channel = channel.id().to_string();
        let save_error = self.config.save(&self.home).err();
        self.remote_requests.cancel();
        self.remote_loading = false;
        self.mirror_test_requests.cancel();
        self.mirror_testing = false;
        self.mirror_confirm_pending = false;
        self.open_select = None;
        self.remote = RemoteInfo::default();
        self.update_links.clear();
        self.update_links_error.clear();
        self.remote_check_hint.clear();
        self.update_dialog = None;
        self.forced_update_shown = false;
        self.optional_update_shown = false;
        self.startup_state = StartupState::Checking;
        self.status_message = format!("正在通过{}检测更新", channel.label());
        if self.portable_ready {
            self.begin_startup_network(cx);
        } else {
            self.start_portable_setup(cx);
        }
        if let Some(error) = save_error {
            self.status_message = error;
        }
        cx.notify();
    }

    fn apply_theme_mode(&mut self, mode: &str, cx: &mut Context<Self>) {
        // 从设置卡片切换外观时立即完成；正在进行的圆形揭示动画直接取消。
        self.theme_reveal = None;
        self.config.appearance_mode = mode.to_string();
        self.dark = self.config.dark();
        self.apply_component_theme(cx);
        let message = match self.config.save(&self.home) {
            Ok(()) => format!(
                "外观已切换：{}",
                match mode {
                    "Dark" => "深色",
                    "Light" => "浅色",
                    _ => "跟随系统",
                }
            ),
            Err(error) => error,
        };
        self.status_message = message;
        cx.notify();
    }

    fn set_theme_dark(&mut self, dark: bool, cx: &mut Context<Self>) {
        self.dark = dark;
        self.config.appearance_mode = if dark { "Dark" } else { "Light" }.into();
        if let Err(error) = self.config.save(&self.home) {
            self.status_message = error;
        }
        self.apply_component_theme(cx);
        cx.notify();
    }

    fn toggle_theme_animated(
        &mut self,
        origin: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.theme_reveal.is_some() {
            return;
        }
        let target_dark = !self.dark;
        if cx.reduce_motion() {
            self.set_theme_dark(target_dark, cx);
            return;
        }
        let target = Palette::for_mode(target_dark, accent_color(&self.config, target_dark));
        self.theme_reveal = Some(ThemeReveal {
            started: Instant::now(),
            origin,
            target_dark,
            target_bg: target.bg,
            target_accent: target.accent,
            switched: false,
            fade_started: None,
        });
        let entity = cx.entity().downgrade();
        cx.spawn_in(window, async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(THEME_REVEAL_EXPAND_MS))
                .await;
            let _ = entity.update_in(cx, |view, _window, cx| {
                let target_dark = {
                    let Some(reveal) = view.theme_reveal.as_mut() else {
                        return;
                    };
                    if reveal.switched {
                        return;
                    }
                    reveal.switched = true;
                    reveal.fade_started = Some(Instant::now());
                    reveal.target_dark
                };
                view.set_theme_dark(target_dark, cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn form_option_summary(&self) -> String {
        let page = match self.page_mode {
            PageMode::All => "全部分 P",
            PageMode::Last => "仅最后分 P",
            PageMode::Specific => "指定分 P",
        };
        if self.config.video_only {
            format!("{page} · 仅视频")
        } else if self.form_mp3 {
            format!("{page} · MP3")
        } else if self.config.audio_only {
            format!("{page} · 仅音频")
        } else if self.form_quality.is_empty() {
            format!("{page} · 跟随全局清晰度")
        } else {
            format!("{page} · {}", self.form_quality)
        }
    }
}

impl AppView {
    fn render_titlebar(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let theme_icon = if self.dark {
            IconName::Sun
        } else {
            IconName::Moon
        };
        let theme_tip = if self.dark {
            "切换到浅色主题"
        } else {
            "切换到深色主题"
        };
        let theme_button = Button::new("title-theme-toggle")
            .ghost()
            .small()
            .icon(theme_icon)
            .tooltip(theme_tip)
            .accessibility_label(theme_tip)
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                this.toggle_theme_animated(event.position(), window, cx);
            }));
        TitleBar::new()
            .bg(theme.bg)
            .child(
                h_flex()
                    .w_full()
                    .min_w(px(0.))
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .pr(px(6.))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .w(px(26.))
                                    .h(px(26.))
                                    .rounded(px(8.))
                                    .bg(theme.accent)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        Icon::new(IconName::Download).text_color(theme.on_accent),
                                    ),
                            )
                            .child(txt("BiliDownloader", 15., theme.ink, FontWeight::SEMIBOLD)),
                    )
                    .child(theme_button),
            )
            .into_any_element()
    }

    /// 主题切换时从右上角按钮位置扩散到全窗口的圆形揭示动画。
    fn render_theme_reveal(&self) -> Option<AnyElement> {
        let reveal = self.theme_reveal?;
        let (radius_ratio, fill_alpha, ring_alpha) = if reveal.switched {
            let fade = reveal
                .fade_started
                .map(|started| {
                    started.elapsed().as_secs_f32() / (THEME_REVEAL_FADE_MS as f32 / 1000.0)
                })
                .unwrap_or(0.0)
                .clamp(0.0, 1.0);
            (1.0, 1.0 - winui_ease_out(fade), 0.0)
        } else {
            let expand = (reveal.started.elapsed().as_secs_f32()
                / (THEME_REVEAL_EXPAND_MS as f32 / 1000.0))
                .clamp(0.0, 1.0);
            (cubic_bezier(0.4, 0.0, 0.2, 1.0, expand), 1.0, 1.0)
        };
        if fill_alpha <= 0.001 {
            return None;
        }
        let origin = reveal.origin;
        let target_bg = reveal.target_bg;
        let target_accent = reveal.target_accent;
        let overlay = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let corners = [
                    bounds.origin,
                    point(bounds.origin.x + bounds.size.width, bounds.origin.y),
                    point(bounds.origin.x, bounds.origin.y + bounds.size.height),
                    point(
                        bounds.origin.x + bounds.size.width,
                        bounds.origin.y + bounds.size.height,
                    ),
                ];
                let max_radius = corners
                    .iter()
                    .map(|corner| {
                        let dx = f32::from(corner.x - origin.x);
                        let dy = f32::from(corner.y - origin.y);
                        (dx * dx + dy * dy).sqrt()
                    })
                    .fold(0.0, f32::max)
                    + 8.0;
                let radius = max_radius * radius_ratio.max(0.001);
                if let Some(path) = circle_path(origin, radius, None) {
                    window.paint_path(path, target_bg.opacity(fill_alpha));
                }
                if ring_alpha > 0.0 {
                    if let Some(path) = circle_path(origin, radius, Some(px(10.))) {
                        window.paint_path(path, target_accent.opacity(0.16 * ring_alpha));
                    }
                    if let Some(path) = circle_path(origin, radius, Some(px(2.))) {
                        window.paint_path(path, target_accent.opacity(0.55 * ring_alpha));
                    }
                }
            },
        )
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full();
        Some(overlay.into_any_element())
    }

    fn render_sidebar(&mut self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let collapsed = self.config.sidebar_collapsed;
        let mut top_items: Vec<AnyElement> = Vec::new();
        let mut bottom_items: Vec<AnyElement> = Vec::new();
        for page in NAV_PAGES {
            let index = page.index();
            let bounds_slot = self.nav_hover_bounds[index].clone();
            let item = self
                .nav
                .item(index, page.label(), page.icon(), collapsed, theme)
                .h(px(NAV_ITEM_HEIGHT))
                .on_prepaint(move |bounds, _, _| {
                    *bounds_slot.borrow_mut() = Some(bounds);
                })
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if *hovered {
                        this.nav_hovered = Some(index);
                        if !cx.reduce_motion() {
                            this.nav.icons[index].trigger();
                        }
                    } else if this.nav_hovered == Some(index) {
                        this.nav_hovered = None;
                    }
                    cx.notify();
                }))
                .on_click(cx.listener(move |this, _, _, cx| this.navigate_to(page, cx)));
            if index < 3 {
                top_items.push(item.into_any_element());
            } else {
                bottom_items.push(item.into_any_element());
            }
        }

        let top_selection = self.nav.selection(0..3, NAV_ITEM_HEIGHT, NAV_GAP, theme);
        let bottom_selection =
            self.nav
                .selection(3..NAV_PAGES.len(), NAV_ITEM_HEIGHT, NAV_GAP, theme);
        let top_nav = v_flex()
            .relative()
            .w_full()
            .gap(px(NAV_GAP))
            .children(top_selection)
            .children(top_items);
        let bottom_nav = v_flex()
            .relative()
            .w_full()
            .gap(px(NAV_GAP))
            .children(bottom_selection)
            .children(bottom_items);
        let nav_area = v_flex()
            .flex_1()
            .w_full()
            .min_h(px(0.))
            .justify_between()
            .child(div().px(px(8.)).child(top_nav))
            .child(div().px(px(8.)).child(bottom_nav))
            .into_any_element();

        let busy = self.busy();
        let state_color = if busy { theme.amber } else { theme.green };
        let status_card = v_flex()
            .w_full()
            .gap(px(6.))
            .p(px(10.))
            .rounded(px(11.))
            .bg(theme.card)
            .border_1()
            .border_color(theme.stroke)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(6.))
                            .child(dot(state_color))
                            .child(txt(
                                if busy { "下载中" } else { "本地就绪" },
                                11.,
                                theme.muted,
                                FontWeight::MEDIUM,
                            )),
                    )
                    .child(txt(
                        if busy {
                            format!("{}%", self.active_progress)
                        } else {
                            "空闲".to_string()
                        },
                        10.5,
                        state_color,
                        FontWeight::MEDIUM,
                    )),
            )
            .child(if busy {
                animated_progress_bar(
                    SharedString::from(format!("sidebar-progress-{}", self.progress_serial)),
                    self.progress_from,
                    self.progress_to,
                    state_color,
                    theme,
                    4.,
                )
            } else {
                txt("队列停止时会保留进度", 10., theme.faint, FontWeight::NORMAL).into_any_element()
            });

        let compact_status = v_flex()
            .w(px(36.))
            .h(px(36.))
            .items_center()
            .justify_center()
            .gap(px(1.))
            .rounded(px(4.))
            .child(dot(state_color))
            .child(txt(
                if busy {
                    format!("{}%", self.active_progress)
                } else {
                    "就绪".to_string()
                },
                9.5,
                if busy { state_color } else { theme.faint },
                FontWeight::MEDIUM,
            ));

        let collapse_button = Button::new("sidebar-toggle")
            .ghost()
            .icon(if collapsed {
                IconName::PanelLeftOpen
            } else {
                IconName::PanelLeftClose
            })
            .tooltip(if collapsed {
                "展开侧栏"
            } else {
                "折叠侧栏"
            })
            .on_click(cx.listener(|this, _, _, cx| this.toggle_sidebar(cx)));

        let header: AnyElement = if collapsed {
            h_flex()
                .w_full()
                .pt(px(14.))
                .pb(px(8.))
                .justify_center()
                .child(collapse_button)
                .into_any_element()
        } else {
            h_flex()
                .w_full()
                .px(px(14.))
                .pt(px(14.))
                .pb(px(8.))
                .items_center()
                .justify_between()
                .gap(px(6.))
                .child(txt("工作区", 11., theme.faint, FontWeight::SEMIBOLD))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(6.))
                        .child(pill(&format!("{} 项", self.queue.len()), theme.accent))
                        .child(collapse_button),
                )
                .into_any_element()
        };

        let footer: AnyElement = if collapsed {
            v_flex()
                .w_full()
                .items_center()
                .px(px(8.))
                .pb(px(10.))
                .gap(px(8.))
                .child(compact_status)
                .into_any_element()
        } else {
            v_flex()
                .w_full()
                .px(px(8.))
                .pb(px(10.))
                .gap(px(8.))
                .child(status_card)
                .into_any_element()
        };

        let width_from = self.sidebar_from;
        let width_to = self.sidebar_to;
        v_flex()
            .h_full()
            .flex_shrink_0()
            .bg(theme.bg)
            .border_r_1()
            .border_color(theme.stroke)
            .child(header)
            .child(nav_area)
            .child(footer)
            .with_animation(
                SharedString::from(format!("sidebar-width-{}", self.sidebar_serial)),
                winui_animation(167, winui_ease_move),
                move |this, delta| this.w(px(width_from + (width_to - width_from) * delta)),
            )
            .into_any_element()
    }

    /// 折叠为图标栏后，悬停导航项时在其右侧显示名称，保持图标可发现。
    fn render_nav_tooltip(&self, theme: Palette) -> Option<AnyElement> {
        if !self.config.sidebar_collapsed {
            return None;
        }
        let index = self.nav_hovered?;
        let page = NAV_PAGES.get(index).copied()?;
        let bounds = (*self.nav_hover_bounds.get(index)?.borrow()).clone()?;
        let tip = h_flex()
            .px(px(10.))
            .py(px(6.))
            .rounded(px(4.))
            .bg(theme.card)
            .border_1()
            .border_color(theme.stroke)
            .shadow(vec![BoxShadow {
                color: rgba(0x00000059).into(),
                offset: point(px(0.), px(4.)),
                blur_radius: px(12.),
                spread_radius: px(0.),
                inset: false,
            }])
            .occlude()
            .child(txt(page.label(), 12., theme.ink, FontWeight::MEDIUM))
            .into_any_element();
        Some(
            deferred(
                anchored()
                    .position(point(bounds.right() + px(8.), bounds.top() + px(7.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(tip),
            )
            .into_any_element(),
        )
    }

    fn render_select_popup(&self, theme: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let kind = self.open_select?;
        let bounds = {
            let slot = match kind {
                SelectKind::AccentSource => &self.accent_select_bounds,
                SelectKind::LogLevel => &self.log_select_bounds,
                SelectKind::UpdateChannel => &self.update_channel_select_bounds,
                SelectKind::QualityPriority => &self.dfn_priority_select_bounds,
                SelectKind::FrameRate => &self.fps_select_bounds,
            };
            slot.borrow().clone()?
        };
        let options: Vec<(String, String)> = match kind {
            SelectKind::AccentSource => vec![
                ("manual".to_string(), "手动选择".to_string()),
                ("system".to_string(), "跟随 Windows".to_string()),
            ],
            SelectKind::LogLevel => vec![
                ("simple".to_string(), "简洁".to_string()),
                ("detail".to_string(), "详细".to_string()),
            ],
            SelectKind::UpdateChannel => {
                vec![
                    ("github-raw".to_string(), "GitHub Raw（备用）".to_string()),
                    (
                        "github-mirror".to_string(),
                        "GitHub 国内镜像（默认）".to_string(),
                    ),
                ]
            }
            SelectKind::QualityPriority => {
                let mut options = vec![("auto".to_string(), "自动（最高清晰度）".to_string())];
                options.extend(
                    QUALITY_VALUES
                        .iter()
                        .map(|(value, _)| (value.to_string(), value.to_string())),
                );
                options
            }
            SelectKind::FrameRate => {
                let mut options = vec![(
                    "auto".to_string(),
                    format!("自动（当前 {:.0} Hz）", self.display_hz.round()),
                )];
                options.extend(
                    MOTION_FPS_PRESETS
                        .iter()
                        .map(|value| (value.to_string(), format!("{value} fps"))),
                );
                if let Some(value) = configured_motion_fps(&self.config.fps_limit) {
                    if !MOTION_FPS_PRESETS.contains(&value) {
                        options.push((value.to_string(), format!("{value} fps（自定义）")));
                    }
                }
                options
            }
        };
        let current: String = match kind {
            SelectKind::AccentSource => {
                if self.config.accent_follow_system {
                    "system".to_string()
                } else {
                    "manual".to_string()
                }
            }
            SelectKind::LogLevel => {
                if self.config.log_level.eq_ignore_ascii_case("detail") {
                    "detail".to_string()
                } else {
                    "simple".to_string()
                }
            }
            SelectKind::UpdateChannel => self.config.update_channel().id().to_string(),
            SelectKind::QualityPriority => {
                quality_priority_option(&self.config.dfn_priority).to_string()
            }
            SelectKind::FrameRate => configured_motion_fps(&self.config.fps_limit)
                .map(|value| value.to_string())
                .unwrap_or_else(|| "auto".to_string()),
        };
        let option_count = options.len();
        let menu_height =
            8.0 + option_count as f32 * 32.0 + option_count.saturating_sub(1) as f32 * 2.0;
        let mut items: Vec<AnyElement> = Vec::new();
        for (value, label) in options {
            let selected = current == value;
            let bg = if selected {
                theme.control_checked
            } else {
                theme.transparent
            };
            items.push(
                h_flex()
                    .id(SharedString::from(format!("winui-option-{kind:?}-{value}")))
                    .w_full()
                    .h(px(32.))
                    .px(px(6.))
                    .gap(px(8.))
                    .rounded(px(4.))
                    .items_center()
                    .bg(bg)
                    .hover(move |style| {
                        style.bg(if selected {
                            theme.control_checked
                        } else {
                            theme.hover
                        })
                    })
                    .active(move |style| style.bg(theme.press))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_select = None;
                        match kind {
                            SelectKind::AccentSource => {
                                this.set_accent_follow_system(value == "system", cx)
                            }
                            SelectKind::LogLevel => this.set_log_level(&value, cx),
                            SelectKind::UpdateChannel => this.set_update_channel(&value, cx),
                            SelectKind::QualityPriority => this.set_quality_priority(&value, cx),
                            SelectKind::FrameRate => this.set_frame_rate(&value, cx),
                        }
                        cx.notify();
                    }))
                    .child(div().w(px(3.)).h(px(16.)).rounded_full().bg(if selected {
                        theme.accent
                    } else {
                        theme.transparent
                    }))
                    .child(div().flex_1().child(txt(
                        label.to_string(),
                        12.5,
                        theme.ink,
                        FontWeight::NORMAL,
                    )))
                    .into_any_element(),
            );
        }
        let menu = v_flex()
            .id("winui-select-popup")
            .w(px(226.))
            .p(px(4.))
            .gap(px(2.))
            .rounded(px(8.))
            .bg(theme.card)
            .border_1()
            .border_color(theme.stroke)
            .shadow(vec![BoxShadow {
                color: rgba(0x00000066).into(),
                offset: point(px(0.), px(6.)),
                blur_radius: px(18.),
                spread_radius: px(0.),
                inset: false,
            }])
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.open_select = None;
                cx.notify();
            }))
            .children(items)
            .with_animation(
                SharedString::from(format!("winui-select-open-{}", self.select_popup_serial)),
                winui_popup_motion(),
                move |this, delta| this.h(px(menu_height * delta)).overflow_hidden(),
            )
            .into_any_element();
        Some(
            deferred(
                anchored()
                    .position(point(bounds.left(), bounds.bottom() + px(4.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(menu),
            )
            .into_any_element(),
        )
    }

    fn open_update_url(&mut self, url: &str, cx: &mut Context<Self>) {
        let url = url.trim();
        if url.is_empty() {
            self.status_message = "更新地址缺失，请联系作者".into();
        } else {
            match util::open_url(url) {
                Ok(()) => self.status_message = "已在浏览器打开更新下载地址".into(),
                Err(error) => self.status_message = error,
            }
        }
        cx.notify();
    }

    fn render_update_dialog(
        &mut self,
        theme: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let kind = self.update_dialog?;
        let forced = kind == UpdateDialogKind::Forced;
        let title = if forced {
            "需要更新"
        } else {
            "发现新版本"
        };
        let description = if forced {
            "此版本必须更新后才能继续使用。请选择下方下载方式，安装完成后重新启动程序。"
        } else {
            "本次不是强制更新，你可以稍后再更新。"
        };
        let latest_version = if self.remote.prog_ver.trim().is_empty() {
            "—".to_string()
        } else {
            format!("v{}", self.remote.prog_ver.trim())
        };
        let raw_log = self.remote.log.trim();
        let log = if raw_log.is_empty() && forced {
            "暂无更新说明"
        } else {
            raw_log
        };
        let links = self.update_links.clone();
        let links_error = self.update_links_error.clone();
        let fallback_url = self.remote.url.trim().to_string();

        let header_left = h_flex()
            .items_center()
            .gap(px(9.))
            .child(
                Icon::new(if forced {
                    IconName::TriangleAlert
                } else {
                    IconName::Sparkles
                })
                .size_5()
                .text_color(if forced { theme.danger } else { theme.accent }),
            )
            .child(txt(title, 18., theme.ink, FontWeight::SEMIBOLD));
        let mut header = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .child(header_left);
        if !forced {
            header = header.child(
                div()
                    .id("optional-update-close")
                    .size(px(30.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |style| style.bg(theme.hover))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_dialog = None;
                        cx.notify();
                    }))
                    .child(Icon::new(IconName::X).size_4().text_color(theme.muted)),
            );
        }

        let version_row = h_flex()
            .items_center()
            .gap(px(9.))
            .child(txt(
                format!("当前版本 v{APP_VERSION}"),
                12.,
                theme.muted,
                FontWeight::NORMAL,
            ))
            .child(txt("→", 12., theme.faint, FontWeight::NORMAL))
            .child(txt(
                format!("最新版本 {latest_version}"),
                12.,
                theme.accent,
                FontWeight::SEMIBOLD,
            ));

        let mut panel = v_flex()
            .id("update-dialog-panel")
            .w(px(640.))
            .max_w_full()
            .p(px(22.))
            .gap(px(14.))
            .rounded(px(14.))
            .bg(theme.card)
            .border_1()
            .border_color(theme.stroke)
            .shadow(vec![BoxShadow {
                color: rgba(0x00000080).into(),
                offset: point(px(0.), px(12.)),
                blur_radius: px(38.),
                spread_radius: px(0.),
                inset: false,
            }])
            .occlude()
            .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .child(header)
            .child(version_row)
            .child(txt(
                description.to_string(),
                12.,
                if forced { theme.danger } else { theme.muted },
                if forced {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                },
            ));

        if !log.is_empty() {
            panel = panel.child(
                v_flex()
                    .id("update-dialog-log")
                    .w_full()
                    .max_h(px(190.))
                    .overflow_y_scroll()
                    .p(px(11.))
                    .rounded(px(9.))
                    .bg(theme.bg)
                    .border_1()
                    .border_color(theme.stroke)
                    .child(txt(log.to_string(), 11.5, theme.muted, FontWeight::NORMAL)),
            );
        }
        if links.is_empty() && !links_error.is_empty() {
            panel = panel.child(txt(
                format!("更新渠道读取失败：{links_error}"),
                11.,
                theme.amber,
                FontWeight::NORMAL,
            ));
        }

        let mut action_buttons: Vec<AnyElement> = Vec::new();
        if links.is_empty() {
            if !fallback_url.is_empty() {
                let url = fallback_url.clone();
                action_buttons.push(
                    Button::new("update-dialog-download")
                        .primary()
                        .icon(if forced {
                            IconName::Download
                        } else {
                            IconName::ExternalLink
                        })
                        .label(if forced { "更新" } else { "前往下载" })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_update_url(&url, cx);
                        }))
                        .into_any_element(),
                );
            }
        } else {
            for (index, link) in links.into_iter().enumerate() {
                let url = link.url;
                action_buttons.push(
                    Button::new(SharedString::from(format!("update-dialog-link-{index}")))
                        .primary()
                        .icon(IconName::ExternalLink)
                        .label(link.name)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_update_url(&url, cx);
                        }))
                        .into_any_element(),
                );
            }
        }

        let left_button: AnyElement = if forced {
            Button::new("forced-update-quit")
                .outline()
                .label("退出")
                .on_click(cx.listener(|_, _, _, cx| cx.quit()))
                .into_any_element()
        } else {
            Button::new("optional-update-later")
                .ghost()
                .label("稍后")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.update_dialog = None;
                    cx.notify();
                }))
                .into_any_element()
        };
        let has_actions = !action_buttons.is_empty();
        let actions = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(left_button)
            .child(
                h_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .justify_end()
                    .flex_wrap()
                    .gap(px(8.))
                    .children(action_buttons),
            );
        panel = panel.child(actions);
        if !has_actions {
            panel = panel.child(txt(
                "更新地址缺失，请联系作者",
                11.,
                theme.amber,
                FontWeight::NORMAL,
            ));
        }

        let mut mask = div()
            .id("update-dialog-backdrop")
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000099))
            .occlude();
        if !forced {
            mask = mask.on_click(cx.listener(|this, _, _, cx| {
                this.update_dialog = None;
                cx.notify();
            }));
        }
        let panel = panel.with_animation(
            SharedString::from(format!("update-dialog-enter-{}", self.update_dialog_serial)),
            winui_animation(250, winui_ease_out),
            |this, delta| {
                this.opacity(0.4 + 0.6 * delta)
                    .relative()
                    .top(px((1.0 - delta) * 12.0))
            },
        );
        Some(mask.child(panel).into_any_element())
    }

    fn render_startup_gate(&mut self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let titlebar = self.render_titlebar(theme, cx);
        let failed = matches!(self.startup_state, StartupState::Failed(_));
        let environment_failed = failed && !self.portable_ready;
        let preparing = !failed && !self.portable_ready;
        let mut card = v_flex()
            .w(px(520.))
            .max_w_full()
            .p(px(28.))
            .gap(px(14.))
            .items_center()
            .rounded(px(16.))
            .bg(theme.card)
            .border_1()
            .border_color(theme.stroke)
            .shadow(vec![BoxShadow {
                color: rgba(0x00000080).into(),
                offset: point(px(0.), px(12.)),
                blur_radius: px(38.),
                spread_radius: px(0.),
                inset: false,
            }])
            .child(
                div()
                    .size(px(58.))
                    .rounded_full()
                    .bg(theme.card_alt)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(if failed {
                        Icon::new(IconName::TriangleAlert)
                            .size_7()
                            .text_color(theme.danger)
                            .into_any_element()
                    } else if self.mirror_confirm_pending {
                        Icon::new(IconName::CircleCheck)
                            .size_7()
                            .text_color(theme.green)
                            .into_any_element()
                    } else {
                        spinning_loader(theme.accent, 28.)
                    }),
            )
            .child(txt(
                if environment_failed {
                    "无法准备运行环境"
                } else if failed {
                    "无法检测更新"
                } else if preparing {
                    "正在准备便携版组件"
                } else if self.mirror_testing {
                    "正在测速国内镜像"
                } else if self.mirror_confirm_pending {
                    "请确认国内镜像"
                } else {
                    "正在检测更新"
                },
                20.,
                theme.ink,
                FontWeight::SEMIBOLD,
            ))
            .child(
                txt(
                    if environment_failed {
                        "便携版组件初始化失败。请检查 TEMP 目录写入权限后重试。"
                    } else if failed {
                        "程序无法启动。请检查网络连接后重新打开 BiliDownloader。"
                    } else if preparing {
                        "首次启动会解压内置运行组件，请稍候。"
                    } else if self.mirror_testing {
                        "正在测试当前网络下各个 GitHub 国内镜像的可用性与延迟，完成后会自动选择最快镜像。"
                    } else if self.mirror_confirm_pending {
                        "测速完成，已标记延迟最低的镜像；你可以改选其他镜像，确认后继续检测更新。"
                    } else {
                        "正在连接更新服务器，请稍候。"
                    },
                    12.,
                    theme.muted,
                    FontWeight::NORMAL,
                )
                .text_center(),
            );

        if !self.mirror_tests.is_empty() {
            let mut rows: Vec<AnyElement> = Vec::new();
            for result in &self.mirror_tests {
                let selected = result.id == self.config.update_mirror;
                let latency = result
                    .latency_ms
                    .map(|latency| format!("{latency} ms"))
                    .unwrap_or_else(|| util::trim_text(&result.error, 28));
                let color = if result.latency_ms.is_some() {
                    theme.green
                } else {
                    theme.danger
                };
                let mut row = h_flex()
                    .id(SharedString::from(format!("startup-mirror-{}", result.id)))
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(5.))
                    .bg(if selected {
                        theme.selected
                    } else {
                        theme.transparent
                    })
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(6.))
                            .child(div().size(px(7.)).rounded_full().bg(if selected {
                                theme.accent
                            } else {
                                color
                            }))
                            .child(txt(
                                result.label.clone(),
                                11.5,
                                theme.ink,
                                FontWeight::NORMAL,
                            )),
                    )
                    .child(txt(latency, 10.5, color, FontWeight::MEDIUM));
                if self.mirror_confirm_pending {
                    let id = result.id.clone();
                    row = row
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_startup_mirror(&id, cx);
                        }));
                } else if failed {
                    let id = result.id.clone();
                    row = row
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.config.update_mirror = id.clone();
                            let _ = this.config.save(&this.home);
                            this.restart_startup_check(UpdateChannel::GithubMirror, cx);
                        }));
                }
                rows.push(row.into_any_element());
            }
            card = card.child(
                v_flex()
                    .w_full()
                    .gap(px(2.))
                    .child(txt(
                        if failed {
                            "国内镜像测速结果（点击镜像重试）"
                        } else {
                            "国内镜像测速结果"
                        },
                        11.,
                        theme.muted,
                        FontWeight::MEDIUM,
                    ))
                    .children(rows),
            );
        }

        if self.mirror_confirm_pending {
            let selected_label = self.config.selected_mirror().host;
            card = card.child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        Button::new("startup-mirror-retest")
                            .ghost()
                            .icon(IconName::RefreshCw)
                            .label("重新测速")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.start_mirror_test_async(true, true, cx);
                            })),
                    )
                    .child(
                        Button::new("startup-mirror-confirm")
                            .primary()
                            .icon(IconName::Check)
                            .label(format!("使用 {selected_label} 并继续"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.confirm_startup_mirror(cx);
                            })),
                    ),
            );
        }

        if let StartupState::Failed(error) = &self.startup_state {
            card = card.child(
                div()
                    .w_full()
                    .p(px(11.))
                    .rounded(px(9.))
                    .bg(theme.input)
                    .border_1()
                    .border_color(theme.stroke)
                    .child(txt(error.clone(), 11.5, theme.danger, FontWeight::NORMAL)),
            );
            let current = self.config.update_channel();
            let alternate = match current {
                UpdateChannel::GithubRaw => UpdateChannel::GithubMirror,
                UpdateChannel::GithubMirror => UpdateChannel::GithubRaw,
            };
            let mut retry_row = h_flex().items_center().gap(px(8.)).child(
                Button::new("startup-retry-same")
                    .primary()
                    .icon(IconName::RefreshCw)
                    .label("重试")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.restart_startup_check(current, cx);
                    })),
            );
            if self.portable_ready {
                retry_row = retry_row.child(
                    Button::new("startup-retry-alternate")
                        .outline()
                        .label(format!("改用{}重试", alternate.label()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.restart_startup_check(alternate, cx);
                        })),
                );
            }
            card = card.child(
                retry_row.child(
                    Button::new("startup-failed-exit")
                        .ghost()
                        .label("退出")
                        .on_click(cx.listener(|_, _, _, cx| cx.quit())),
                ),
            );
        }

        v_flex()
            .size_full()
            .bg(theme.bg)
            .text_color(theme.ink)
            .font_family(".SystemUIFont")
            .child(titlebar)
            .child(
                h_flex()
                    .flex_1()
                    .min_h(px(0.))
                    .items_center()
                    .justify_center()
                    .child(card),
            )
            .into_any_element()
    }

    fn render_metrics(&self, theme: Palette) -> AnyElement {
        let (total, pending, _, success, failed_or_stopped) = self.counts();
        let active = self.active_index.and_then(|index| self.queue.get(index));
        let progress = if active.is_some() {
            self.active_progress.to_string()
        } else {
            "--".to_string()
        };
        let progress_sub = active
            .map(|item| util::trim_text(&item.url, 28))
            .unwrap_or_else(|| "暂无活动任务".to_string());
        h_flex()
            .gap(px(12.))
            .items_stretch()
            .child(metric_card(
                theme,
                "队列任务",
                total.to_string(),
                "项",
                format!("等待 {pending} 项"),
                theme.cyan,
            ))
            .child(metric_card(
                theme,
                "当前进度",
                progress,
                "%",
                progress_sub,
                theme.accent,
            ))
            .child(metric_card(
                theme,
                "已完成",
                success.to_string(),
                "项",
                format!("历史记录 {} 条", self.history.len()),
                theme.green,
            ))
            .child(metric_card(
                theme,
                "失败 / 已停止",
                failed_or_stopped.to_string(),
                "项",
                "可通过「开始下载」重试".to_string(),
                theme.pink,
            ))
            .into_any_element()
    }

    fn render_home_page(&mut self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let header = page_header(
            "首页",
            &format!("By AnMo_C · v{APP_VERSION} · 本地优先的 B 站下载器"),
            theme,
            Button::new("home-check-update")
                .outline()
                .icon(IconName::RefreshCw)
                .loading(self.remote_loading)
                .loading_icon(IconName::RefreshCw)
                .label(if self.remote_loading {
                    "检查中…"
                } else {
                    "检查更新"
                })
                .disabled(self.remote_loading)
                .on_click(cx.listener(|this, _, _, cx| this.fetch_remote_async(true, cx)))
                .into_any_element(),
        );

        let mut announcement_rows: Vec<AnyElement> = Vec::new();
        if self.remote_loading {
            announcement_rows.push(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(px(8.))
                    .child(spinning_loader(theme.amber, 16.))
                    .child(txt(
                        "正在获取公告与版本信息…",
                        12.,
                        theme.muted,
                        FontWeight::NORMAL,
                    ))
                    .into_any_element(),
            );
        } else if !self.remote.error.is_empty() {
            announcement_rows.push(
                h_flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        Icon::new(IconName::CircleAlert)
                            .text_color(theme.amber)
                            .size_4(),
                    )
                    .child(div().flex_1().min_w(px(0.)).child(txt(
                        format!("公告获取失败：{}", self.remote.error),
                        11.5,
                        theme.muted,
                        FontWeight::NORMAL,
                    )))
                    .into_any_element(),
            );
        } else {
            announcement_rows.push(multiline_label(&self.remote.ad, 13., theme.ink));
        }
        let announcement = section_card("公告", "", theme, announcement_rows);

        let update = update_status(&self.remote, APP_VERSION);
        let newer = update.available;
        let failed = !self.remote.error.is_empty();
        let (version_status, version_color) = if update.forced {
            ("发现新版本（需要强制更新）", theme.danger)
        } else if newer {
            ("发现新版本", theme.amber)
        } else if failed {
            ("更新检测失败", theme.danger)
        } else if self.remote.fetched {
            ("当前已是最新版本", theme.green)
        } else {
            ("尚未获取版本信息", theme.faint)
        };
        let remote_version_label = if self.remote.prog_ver.is_empty() {
            "—".to_string()
        } else {
            format!("v{}", self.remote.prog_ver)
        };
        let mut version_rows: Vec<AnyElement> = vec![
            info_row("当前版本", &format!("v{APP_VERSION}"), theme),
            info_row("远端版本", &remote_version_label, theme),
            h_flex()
                .items_center()
                .gap(px(7.))
                .child(
                    Icon::new(if update.forced {
                        IconName::TriangleAlert
                    } else if newer {
                        IconName::Sparkles
                    } else if failed {
                        IconName::CircleAlert
                    } else if self.remote.fetched {
                        IconName::CircleCheck
                    } else {
                        IconName::Clock
                    })
                    .size_4()
                    .text_color(version_color),
                )
                .child(txt(version_status, 11.5, version_color, FontWeight::MEDIUM))
                .into_any_element(),
        ];
        if !self.remote_check_hint.is_empty() {
            version_rows.push(
                txt(
                    self.remote_check_hint.clone(),
                    11.,
                    theme.faint,
                    FontWeight::NORMAL,
                )
                .into_any_element(),
            );
        }
        if self.remote.fetched {
            version_rows.push(
                Button::new("home-version-log")
                    .ghost()
                    .small()
                    .icon(IconName::Info)
                    .label("查看更新日志")
                    .on_click(cx.listener(|this, _, _, cx| this.navigate_to(Page::About, cx)))
                    .into_any_element(),
            );
        }
        let version_card = section_card("版本检查", "", theme, version_rows);

        let actions_card = section_card(
            "快捷操作",
            "",
            theme,
            vec![
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        Button::new("home-go-download")
                            .primary()
                            .icon(IconName::Download)
                            .label("去下载")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.go_to_download(DownloadTab::Single, cx)
                            })),
                    )
                    .child(
                        Button::new("home-go-queue")
                            .outline()
                            .icon(IconName::ListVideo)
                            .label("下载队列")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.go_to_download(DownloadTab::Queue, cx)
                            })),
                    )
                    .child(
                        Button::new("home-go-login")
                            .outline()
                            .icon(IconName::UserRound)
                            .label("去登录")
                            .on_click(
                                cx.listener(|this, _, _, cx| this.navigate_to(Page::Login, cx)),
                            ),
                    )
                    .into_any_element(),
            ],
        );

        let ffmpeg_ok = self.config.ffmpeg_path(&self.home).is_file();
        let aria2c_path = self.config.aria2c_path(&self.home);
        let core_files = [
            ("BBDown.exe", bbdown::available(&self.home)),
            ("ffmpeg.exe", ffmpeg_ok),
            ("aria2c.exe", aria2c_path.is_file()),
            (
                "curl.exe",
                crate::portable::tool_path(&self.home, "curl.exe").is_file(),
            ),
        ];
        let mut core_rows: Vec<AnyElement> = Vec::new();
        for (name, ok) in core_files {
            core_rows.push(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                Icon::new(if ok {
                                    IconName::CircleCheck
                                } else {
                                    IconName::CircleX
                                })
                                .size_4()
                                .text_color(if ok {
                                    theme.green
                                } else {
                                    theme.danger
                                }),
                            )
                            .child(txt(name, 12., theme.ink, FontWeight::MEDIUM)),
                    )
                    .child(txt(
                        if ok { "已就绪" } else { "缺失" },
                        11.,
                        if ok { theme.green } else { theme.danger },
                        FontWeight::MEDIUM,
                    ))
                    .into_any_element(),
            );
        }
        let core_card = section_card("核心文件状态", "", theme, core_rows);

        let grid = h_flex()
            .w_full()
            .gap(px(14.))
            .items_start()
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(14.))
                    .child(announcement)
                    .child(actions_card),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(14.))
                    .child(version_card)
                    .child(core_card),
            );
        let body = v_flex()
            .id("home-scroll")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .child(grid);
        v_flex()
            .flex_1()
            .min_h(px(0.))
            .gap(px(14.))
            .child(header)
            .child(body)
            .into_any_element()
    }

    fn render_download_page(&mut self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let header = page_header(
            "下载",
            "单个下载与下载队列共用同一套下载选项；队列可按顺序批量处理多个任务。",
            theme,
            Button::new("download-open-dir")
                .outline()
                .icon(IconName::FolderOpen)
                .label("打开下载目录")
                .on_click(cx.listener(|this, _, _, cx| this.open_output(cx)))
                .into_any_element(),
        );
        let subnav = self.render_download_subnav(theme, cx);
        let content = match self.download_tab {
            DownloadTab::Single => self.render_download_single_content(theme, cx),
            DownloadTab::Queue => self.render_download_queue_content(theme, cx),
        };
        let content = entrance_animated(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.))
                .min_h(px(0.))
                .child(content),
            "download-enter",
            &self.download_enter,
        );
        v_flex()
            .flex_1()
            .min_h(px(0.))
            .gap(px(14.))
            .child(header)
            .child(
                h_flex()
                    .flex_1()
                    .min_h(px(0.))
                    .gap(px(16.))
                    .items_stretch()
                    .child(subnav)
                    .child(content),
            )
            .into_any_element()
    }

    fn render_download_subnav(&mut self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let items = DownloadTab::ALL.map(|tab| {
            let index = tab.index();
            self.download_nav
                .item(index, tab.label(), tab.icon(), false, theme)
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if *hovered && !cx.reduce_motion() {
                        this.download_nav.icons[index].trigger();
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _, _, cx| this.set_download_tab(tab, cx)))
        });
        self.download_nav.secondary_track("下载方式", items, theme)
    }

    fn render_download_single_content(
        &mut self,
        theme: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let metrics = self.render_metrics(theme);
        let new_card = self.render_new_download_card(theme, cx);
        let history = self.render_history_card(theme, cx);
        let active = self.render_active_card(theme, cx);
        v_flex()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .gap(px(14.))
            .child(metrics)
            .child(
                h_flex()
                    .flex_1()
                    .min_h(px(0.))
                    .gap(px(14.))
                    .items_stretch()
                    .child(
                        v_flex()
                            .id("download-left-scroll")
                            .flex_1()
                            .min_w(px(0.))
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .gap(px(14.))
                            .child(new_card)
                            .child(history),
                    )
                    .child(active),
            )
            .into_any_element()
    }

    fn render_new_download_card(&mut self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let busy = self.busy();
        let url_header = h_flex()
            .items_center()
            .justify_between()
            .child(
                h_flex()
                    .items_center()
                    .gap(px(6.))
                    .child(Icon::new(IconName::Link).text_color(theme.accent))
                    .child(txt("视频地址", 13., theme.ink, FontWeight::SEMIBOLD)),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        Button::new("paste-url")
                            .ghost()
                            .small()
                            .icon(IconName::ClipboardPaste)
                            .label("粘贴")
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.paste_clipboard(ClipboardTarget::Url, cx)
                            })),
                    )
                    .child(
                        Button::new("clear-url")
                            .ghost()
                            .small()
                            .label("清空")
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.url_input
                                    .update(cx, |state, cx| state.set_value("", window, cx));
                                cx.notify();
                            })),
                    ),
            );

        let page_modes = [
            (PageMode::All, "全部分 P / 剧集"),
            (PageMode::Specific, "指定分 P"),
            (PageMode::Last, "仅最后一个"),
        ];
        let mut page_chips: Vec<AnyElement> = Vec::new();
        for (index, (mode, label)) in page_modes.into_iter().enumerate() {
            page_chips.push(choice_chip(
                &format!("page-mode-{index}"),
                label,
                self.page_mode == mode,
                busy,
                theme,
                cx,
                move |this, cx| {
                    this.page_mode = mode;
                    cx.notify();
                },
            ));
        }

        let follow_label = if self.config.dfn_priority.trim().is_empty() {
            "跟随全局（自动）".to_string()
        } else {
            format!("跟随全局（{}）", self.config.dfn_priority.trim())
        };
        let mp3 = self.form_mp3 && !self.config.video_only;
        let audio_only = mp3 || self.config.audio_only;
        let mut quality_chips: Vec<AnyElement> = Vec::new();
        quality_chips.push(choice_chip(
            "quality-global",
            &follow_label,
            !audio_only && self.form_quality.is_empty(),
            busy || audio_only,
            theme,
            cx,
            |this, cx| {
                this.form_quality.clear();
                this.form_mp3 = false;
                cx.notify();
            },
        ));
        for (value, label) in QUALITY_VALUES {
            let value = (*value).to_string();
            let clicked_value = value.clone();
            quality_chips.push(choice_chip(
                &format!("quality-{value}"),
                label,
                !audio_only && self.form_quality == value,
                busy || audio_only,
                theme,
                cx,
                move |this, cx| {
                    this.form_quality = clicked_value.clone();
                    this.form_mp3 = false;
                    cx.notify();
                },
            ));
        }

        let mut page_section = v_flex()
            .gap(px(6.))
            .child(txt("分 P 范围", 12., theme.muted, FontWeight::MEDIUM))
            .child(
                h_flex()
                    .gap(px(2.))
                    .p(px(2.))
                    .flex_wrap()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(theme.stroke)
                    .bg(theme.layer)
                    .children(page_chips),
            );
        if self.page_mode == PageMode::Specific {
            page_section = page_section.child(
                h_flex()
                    .items_center()
                    .gap(px(8.))
                    .child(txt("分 P 编号", 11., theme.faint, FontWeight::NORMAL))
                    .child(
                        div()
                            .w(px(230.))
                            .child(Input::new(&self.page_input).w_full().disabled(busy)),
                    ),
            );
        }

        let quality_section = v_flex()
            .gap(px(6.))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(6.))
                    .child(txt("清晰度", 12., theme.muted, FontWeight::MEDIUM))
                    .child(txt(
                        if self.account_checking {
                            "正在检测登录状态，高画质需要有效登录"
                        } else if self.account.logged_in {
                            "高画质是否可用由账号权限与片源决定"
                        } else {
                            "未登录：最高仅 720P（TV 接口），扫码登录后可选 1080P 及以上"
                        },
                        11.,
                        theme.faint,
                        FontWeight::NORMAL,
                    )),
            )
            .child(
                h_flex()
                    .gap(px(2.))
                    .p(px(2.))
                    .flex_wrap()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(theme.stroke)
                    .bg(theme.layer)
                    .children(quality_chips),
            );

        let options = h_flex()
            .items_center()
            .gap(px(22.))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(7.))
                    .child(
                        Icon::new(IconName::AudioLines)
                            .text_color(theme.muted)
                            .size_4(),
                    )
                    .child(txt("仅下载音频（MP3）", 12., theme.ink, FontWeight::NORMAL))
                    .child(
                        Switch::new("form-mp3")
                            .checked(mp3)
                            .disabled(busy || self.config.video_only)
                            .on_change(cx.listener(|this, checked, _, cx| {
                                this.form_mp3 = *checked;
                                if *checked {
                                    this.form_video_only = false;
                                }
                                cx.notify();
                            })),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap(px(7.))
                    .child(Icon::new(IconName::Video).text_color(theme.muted).size_4())
                    .child(txt("仅下载视频", 12., theme.ink, FontWeight::NORMAL))
                    .child(
                        Switch::new("form-video-only")
                            .checked(
                                self.config.video_only || (self.form_video_only && !audio_only),
                            )
                            .disabled(busy || audio_only || self.config.video_only)
                            .on_change(cx.listener(|this, checked, _, cx| {
                                this.form_video_only = *checked;
                                cx.notify();
                            })),
                    ),
            );

        let hint = if self.config.video_only {
            "已在设置中开启「全局强制仅下载视频」。"
        } else if mp3 {
            "MP3 模式会跳过封面、字幕与弹幕，下载完成后由 ffmpeg 转为 MP3。"
        } else if self.config.audio_only {
            "已在设置中开启「全局强制仅下载音频」。"
        } else {
            "全部分 P 会显式传入 -p ALL，避免番剧只下载第 1 集。"
        };
        let actions = h_flex()
            .items_center()
            .gap(px(8.))
            .child(
                Button::new("add-to-queue")
                    .outline()
                    .icon(IconName::ListVideo)
                    .label("加入队列")
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.submit_download(false, false, window, cx)
                    })),
            )
            .child(
                Button::new("start-now")
                    .primary()
                    .icon(IconName::Download)
                    .label(if busy { "下载中…" } else { "开始下载" })
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.submit_download(false, true, window, cx)
                    })),
            )
            .child(div().flex_1())
            .child(txt(hint.to_string(), 11., theme.faint, FontWeight::NORMAL));

        v_flex()
            .flex_shrink_0()
            .gap(px(10.))
            .p(px(16.))
            .rounded(px(14.))
            .bg(theme.card)
            .border_1()
            .border_color(theme.stroke)
            .child(
                h_flex().items_center().justify_between().child(
                    h_flex()
                        .items_center()
                        .gap(px(9.))
                        .child(
                            div()
                                .w(px(32.))
                                .h(px(32.))
                                .rounded(px(9.))
                                .bg(theme.accent.opacity(0.14))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(Icon::new(IconName::Download).text_color(theme.accent)),
                        )
                        .child(
                            v_flex()
                                .gap(px(1.))
                                .child(txt("新建下载", 15., theme.ink, FontWeight::SEMIBOLD))
                                .child(txt(
                                    "支持 BV / av / ep / ss 号、网页链接与 b23.tv 短链",
                                    11.,
                                    theme.faint,
                                    FontWeight::NORMAL,
                                )),
                        ),
                ),
            )
            .child(url_header)
            .child(Input::new(&self.url_input).w_full().disabled(busy))
            .child(page_section)
            .child(quality_section)
            .child(options)
            .child(actions)
            .into_any_element()
    }

    fn render_history_card(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut rows: Vec<AnyElement> = Vec::new();
        for entry in self.history.iter().take(5) {
            rows.push(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(9.))
                    .py(px(5.))
                    .child(
                        Icon::new(if entry.success {
                            IconName::CircleCheck
                        } else {
                            IconName::CircleX
                        })
                        .size_4()
                        .text_color(if entry.success {
                            theme.green
                        } else {
                            theme.danger
                        }),
                    )
                    .child(div().flex_1().min_w(px(0.)).child(txt(
                        util::trim_text(&entry.url, 68),
                        12.,
                        theme.ink,
                        FontWeight::NORMAL,
                    )))
                    .child(txt(
                        entry.time.clone(),
                        10.5,
                        theme.faint,
                        FontWeight::NORMAL,
                    ))
                    .into_any_element(),
            );
        }
        let body: AnyElement = if rows.is_empty() {
            v_flex()
                .flex_1()
                .justify_center()
                .items_center()
                .gap(px(4.))
                .child(Icon::new(IconName::Clock).size_7().text_color(theme.faint))
                .child(txt("暂无下载记录", 12., theme.faint, FontWeight::NORMAL))
                .into_any_element()
        } else {
            v_flex()
                .flex_1()
                .min_h(px(0.))
                .gap(px(1.))
                .children(rows)
                .into_any_element()
        };
        v_flex()
            .h(px(205.))
            .flex_shrink_0()
            .rounded(px(14.))
            .bg(theme.card)
            .border_1()
            .border_color(theme.stroke)
            .p(px(16.))
            .gap(px(5.))
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(7.))
                            .child(Icon::new(IconName::Clock).text_color(theme.accent).size_4())
                            .child(txt("最近记录", 14., theme.ink, FontWeight::SEMIBOLD))
                            .child(pill(&format!("{} 条", self.history.len()), theme.accent)),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(4.))
                            .child(
                                Button::new("history-clear")
                                    .ghost()
                                    .small()
                                    .icon(IconName::Trash)
                                    .label("清除")
                                    .disabled(self.history.is_empty())
                                    .on_click(cx.listener(|this, _, _, cx| this.clear_history(cx))),
                            )
                            .child(
                                Button::new("history-open-dir")
                                    .ghost()
                                    .small()
                                    .icon(IconName::FolderOpen)
                                    .label("打开目录")
                                    .on_click(cx.listener(|this, _, _, cx| this.open_output(cx))),
                            ),
                    ),
            )
            .child(body)
            .into_any_element()
    }

    fn render_active_card(&mut self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let active = self
            .active_index
            .and_then(|index| self.queue.get(index))
            .cloned();
        let (state_label, state_color) = if self.stopping {
            ("停止中", theme.amber)
        } else if self.active_index.is_some() {
            ("下载中", theme.accent)
        } else if self.queue_running {
            ("准备中", theme.amber)
        } else {
            ("空闲", theme.faint)
        };
        let header = h_flex()
            .items_center()
            .justify_between()
            .child(
                h_flex()
                    .items_center()
                    .gap(px(8.))
                    .child(Icon::new(IconName::Activity).text_color(theme.accent))
                    .child(txt("当前任务", 14., theme.ink, FontWeight::SEMIBOLD)),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap(px(6.))
                    .child(dot(state_color))
                    .child(txt(state_label, 11., state_color, FontWeight::MEDIUM)),
            );

        let body: AnyElement = if let Some(item) = active {
            let title = if item.title.trim().is_empty() {
                if item.progress == 0 {
                    "正在解析视频信息…".to_string()
                } else {
                    "正在下载".to_string()
                }
            } else {
                item.title.clone()
            };
            let progress = if self.stopping {
                self.active_progress
            } else {
                item.progress.max(self.active_progress)
            };
            let mut log_rows: Vec<AnyElement> = Vec::new();
            for line in self.active_logs.iter().rev().take(10) {
                log_rows.push(
                    txt(
                        util::trim_text(line, 80),
                        10.5,
                        theme.muted,
                        FontWeight::NORMAL,
                    )
                    .font_family("Cascadia Mono")
                    .w_full()
                    .line_height(px(16.))
                    .truncate()
                    .flex_shrink_0()
                    .into_any_element(),
                );
            }
            if log_rows.is_empty() {
                log_rows.push(
                    txt("等待 BBDown 输出…", 11., theme.faint, FontWeight::NORMAL)
                        .into_any_element(),
                );
            }
            let buttons = h_flex()
                .gap(px(8.))
                .items_center()
                .child(
                    Button::new("stop-active")
                        .danger()
                        .outline()
                        .icon(IconName::SquareStop)
                        .label(if self.stopping {
                            "停止中…"
                        } else if self.queue_running {
                            "停止队列"
                        } else {
                            "停止下载"
                        })
                        .disabled(self.stopping || self.active_control.is_none())
                        .on_click(cx.listener(|this, _, _, cx| this.stop_queue(cx))),
                )
                .child(
                    Button::new("open-active-output")
                        .outline()
                        .icon(IconName::FolderOpen)
                        .label("打开目录")
                        .on_click(cx.listener(|this, _, _, cx| this.open_output(cx))),
                );
            v_flex()
                .flex_1()
                .min_h(px(0.))
                .gap(px(10.))
                .child(txt(title, 17., theme.ink, FontWeight::SEMIBOLD))
                .child(
                    txt(
                        util::trim_text(&item.url, 96),
                        11.,
                        theme.faint,
                        FontWeight::NORMAL,
                    )
                    .font_family("Cascadia Mono"),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(6.))
                        .child(pill(&item.summary(&self.config), theme.violet))
                        .child(pill(&item.message, theme.accent)),
                )
                .child(
                    v_flex()
                        .gap(px(6.))
                        .child(
                            h_flex()
                                .items_end()
                                .justify_between()
                                .child(txt("下载进度", 11., theme.muted, FontWeight::NORMAL))
                                .child(
                                    h_flex()
                                        .items_end()
                                        .gap(px(3.))
                                        .child(
                                            div()
                                                .text_size(px(25.))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.ink)
                                                .child(progress.to_string()),
                                        )
                                        .child(
                                            div()
                                                .pb(px(3.))
                                                .text_size(px(11.))
                                                .text_color(theme.muted)
                                                .child("%"),
                                        ),
                                ),
                        )
                        .child(animated_progress_bar(
                            SharedString::from(format!("active-progress-{}", self.progress_serial)),
                            self.progress_from,
                            self.progress_to,
                            if self.stopping {
                                theme.amber
                            } else {
                                theme.accent
                            },
                            theme,
                            7.,
                        )),
                )
                .child(
                    v_flex()
                        .gap(px(4.))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(6.))
                                .child(
                                    Icon::new(IconName::Terminal)
                                        .text_color(theme.faint)
                                        .size_4(),
                                )
                                .child(txt(
                                    "运行日志 · 最新在前",
                                    11.,
                                    theme.faint,
                                    FontWeight::NORMAL,
                                )),
                        )
                        .child(
                            v_flex()
                                .id("active-log-panel")
                                .flex_1()
                                .min_h(px(120.))
                                .max_h(px(220.))
                                .overflow_y_scroll()
                                .gap(px(4.))
                                .p(px(11.))
                                .rounded(px(9.))
                                .bg(theme.input)
                                .border_1()
                                .border_color(theme.stroke)
                                .children(log_rows),
                        ),
                )
                .child(buttons)
                .into_any_element()
        } else {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap(px(10.))
                .child(
                    div()
                        .w(px(62.))
                        .h(px(62.))
                        .rounded(px(20.))
                        .bg(theme.accent.opacity(0.12))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(IconName::Download)
                                .size_7()
                                .text_color(theme.accent),
                        ),
                )
                .child(txt(
                    if self.queue_running {
                        "正在准备下一项…"
                    } else {
                        "队列空闲"
                    },
                    15.,
                    theme.ink,
                    FontWeight::SEMIBOLD,
                ))
                .child(
                    txt(
                        if self.queue_running {
                            "等待 BBDown 启动"
                        } else {
                            "在左侧粘贴链接，或到「队列」批量管理下载顺序"
                        },
                        11.5,
                        theme.faint,
                        FontWeight::NORMAL,
                    )
                    .text_center(),
                )
                .child(
                    Button::new("idle-open-dir")
                        .outline()
                        .icon(IconName::FolderOpen)
                        .label("打开下载目录")
                        .on_click(cx.listener(|this, _, _, cx| this.open_output(cx))),
                )
                .into_any_element()
        };
        v_flex()
            .w(px(392.))
            .flex_shrink_0()
            .h_full()
            .min_h(px(0.))
            .rounded(px(14.))
            .bg(theme.card)
            .border_1()
            .border_color(theme.stroke)
            .p(px(18.))
            .gap(px(12.))
            .child(header)
            .child(body)
            .into_any_element()
    }
}

impl AppView {
    fn render_download_queue_content(
        &mut self,
        theme: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = self.busy();
        let can_start = self
            .queue
            .iter()
            .any(|item| item.status != QueueStatus::Success);
        let start_button: AnyElement = if busy {
            Button::new("queue-stop-top")
                .danger()
                .outline()
                .icon(IconName::SquareStop)
                .label(if self.stopping {
                    "停止中…"
                } else if self.queue_running {
                    "停止队列"
                } else {
                    "停止下载"
                })
                .disabled(self.stopping)
                .on_click(cx.listener(|this, _, _, cx| this.stop_queue(cx)))
                .into_any_element()
        } else {
            Button::new("queue-start-top")
                .primary()
                .icon(IconName::Play)
                .label("开始下载")
                .disabled(busy || !can_start)
                .on_click(cx.listener(|this, _, _, cx| this.begin_queue(true, cx)))
                .into_any_element()
        };
        let metrics = self.render_metrics(theme);
        let can_clear_finished = self
            .queue
            .iter()
            .any(|item| item.status == QueueStatus::Success);
        let batch = v_flex()
            .gap(px(7.))
            .p(px(11.))
            .rounded(px(10.))
            .bg(theme.card_alt)
            .border_1()
            .border_color(theme.stroke)
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(6.))
                            .child(Icon::new(IconName::Plus).text_color(theme.accent).size_4())
                            .child(txt("批量添加", 12., theme.ink, FontWeight::MEDIUM)),
                    )
                    .child(txt(
                        format!("使用当前选项：{}", self.form_option_summary()),
                        11.,
                        theme.faint,
                        FontWeight::NORMAL,
                    )),
            )
            .child(
                h_flex()
                    .items_end()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child(Textarea::new(&self.queue_input).w_full().disabled(busy)),
                    )
                    .child(
                        v_flex()
                            .gap(px(6.))
                            .child(
                                Button::new("queue-paste")
                                    .ghost()
                                    .small()
                                    .icon(IconName::ClipboardPaste)
                                    .label("粘贴")
                                    .disabled(busy)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.paste_clipboard(ClipboardTarget::Queue, cx)
                                    })),
                            )
                            .child(
                                Button::new("queue-add")
                                    .outline()
                                    .small()
                                    .icon(IconName::Plus)
                                    .label("添加")
                                    .disabled(busy)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.submit_download(true, false, window, cx)
                                    })),
                            ),
                    ),
            );

        let columns = h_flex()
            .px(px(14.))
            .py(px(7.))
            .gap(px(12.))
            .items_center()
            .border_b_1()
            .border_color(theme.stroke)
            .child(
                div()
                    .w(px(28.))
                    .child(txt("#", 11., theme.faint, FontWeight::MEDIUM)),
            )
            .child(div().flex_1().min_w(px(0.)).child(txt(
                "链接 / 任务",
                11.,
                theme.faint,
                FontWeight::MEDIUM,
            )))
            .child(
                div()
                    .w(px(162.))
                    .child(txt("选项", 11., theme.faint, FontWeight::MEDIUM)),
            )
            .child(
                div()
                    .w(px(130.))
                    .child(txt("状态", 11., theme.faint, FontWeight::MEDIUM)),
            )
            .child(
                div()
                    .w(px(104.))
                    .child(txt("操作", 11., theme.faint, FontWeight::MEDIUM)),
            );

        let items = self.queue.clone();
        let mut rows: Vec<AnyElement> = Vec::new();
        for (index, item) in items.iter().enumerate() {
            let (color, label) = status_style(item.status, theme);
            let active = self.active_index == Some(index);
            let title = if item.title.trim().is_empty() {
                item.url.clone()
            } else {
                item.title.clone()
            };
            let subtitle = if item.title.trim().is_empty() {
                item.message.clone()
            } else {
                item.url.clone()
            };
            let status_area: AnyElement = if item.status == QueueStatus::Downloading {
                v_flex()
                    .gap(px(4.))
                    .child(txt(
                        format!("{label} · {}%", item.progress),
                        11.,
                        color,
                        FontWeight::MEDIUM,
                    ))
                    .child(progress_bar(item.progress, color, theme, 5.))
                    .into_any_element()
            } else {
                v_flex()
                    .gap(px(3.))
                    .child(txt(label, 11.5, color, FontWeight::MEDIUM))
                    .child(txt(
                        util::trim_text(&item.message, 28),
                        10.,
                        theme.faint,
                        FontWeight::NORMAL,
                    ))
                    .into_any_element()
            };
            rows.push(
                h_flex()
                    .id(SharedString::from(format!("queue-row-{index}")))
                    .w_full()
                    .px(px(14.))
                    .py(px(9.))
                    .gap(px(12.))
                    .items_center()
                    .bg(if active {
                        theme.selected
                    } else {
                        theme.transparent
                    })
                    .hover(move |style| style.bg(if active { theme.selected } else { theme.hover }))
                    .child(div().w(px(28.)).flex().items_center().child(
                        if item.status == QueueStatus::Downloading {
                            spinning_loader(color, 16.)
                        } else {
                            txt(
                                format!("{}", index + 1),
                                12.,
                                theme.faint,
                                FontWeight::MEDIUM,
                            )
                            .into_any_element()
                        },
                    ))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(2.))
                            .child(txt(
                                util::trim_text(&title, 88),
                                13.,
                                theme.ink,
                                FontWeight::MEDIUM,
                            ))
                            .child(
                                txt(
                                    util::trim_text(&subtitle, 112),
                                    10.5,
                                    theme.faint,
                                    FontWeight::NORMAL,
                                )
                                .font_family("Cascadia Mono"),
                            ),
                    )
                    .child(div().w(px(162.)).child(txt(
                        item.summary(&self.config),
                        11.,
                        theme.muted,
                        FontWeight::NORMAL,
                    )))
                    .child(div().w(px(130.)).child(status_area))
                    .child(
                        h_flex()
                            .w(px(104.))
                            .items_center()
                            .gap(px(2.))
                            .child(
                                Button::new(SharedString::from(format!("queue-up-{index}")))
                                    .ghost()
                                    .small()
                                    .icon(IconName::ArrowUp)
                                    .tooltip("上移")
                                    .accessibility_label("上移")
                                    .disabled(busy || index == 0)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.move_queue_item(index, -1, cx)
                                    })),
                            )
                            .child(
                                Button::new(SharedString::from(format!("queue-down-{index}")))
                                    .ghost()
                                    .small()
                                    .icon(IconName::ArrowDown)
                                    .tooltip("下移")
                                    .accessibility_label("下移")
                                    .disabled(busy || index + 1 >= items.len())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.move_queue_item(index, 1, cx)
                                    })),
                            )
                            .child(
                                Button::new(SharedString::from(format!("queue-remove-{index}")))
                                    .ghost()
                                    .small()
                                    .icon(IconName::Trash)
                                    .tooltip("移除")
                                    .accessibility_label("移除")
                                    .disabled(busy)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.remove_queue_item(index, cx)
                                    })),
                            ),
                    )
                    .into_any_element(),
            );
        }
        let list: AnyElement = if rows.is_empty() {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap(px(9.))
                .child(
                    div()
                        .w(px(62.))
                        .h(px(62.))
                        .rounded(px(20.))
                        .bg(theme.accent.opacity(0.12))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(IconName::ListVideo)
                                .size_7()
                                .text_color(theme.accent),
                        ),
                )
                .child(txt("队列为空", 15., theme.ink, FontWeight::SEMIBOLD))
                .child(txt(
                    "一次粘贴多个链接或视频号，按顺序批量下载",
                    11.5,
                    theme.faint,
                    FontWeight::NORMAL,
                ))
                .into_any_element()
        } else {
            v_flex()
                .id("queue-list-scroll")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .children(rows)
                .into_any_element()
        };

        let card = v_flex()
            .flex_1()
            .min_h(px(0.))
            .rounded(px(14.))
            .bg(theme.card)
            .border_1()
            .border_color(theme.stroke)
            .overflow_hidden()
            .child(
                h_flex()
                    .px(px(16.))
                    .pt(px(14.))
                    .gap(px(8.))
                    .items_center()
                    .justify_between()
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(Icon::new(IconName::ListVideo).text_color(theme.accent))
                            .child(txt("任务列表", 14., theme.ink, FontWeight::SEMIBOLD))
                            .child(pill(&format!("{} 项", self.queue.len()), theme.accent)),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(6.))
                            .child(start_button)
                            .child(
                                Button::new("queue-clear-finished")
                                    .ghost()
                                    .small()
                                    .icon(IconName::Check)
                                    .label("清除已完成")
                                    .disabled(busy || !can_clear_finished)
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.clear_finished(cx)),
                                    ),
                            )
                            .child(
                                Button::new("queue-clear")
                                    .ghost()
                                    .small()
                                    .icon(IconName::Trash)
                                    .label("清空")
                                    .disabled(busy || self.queue.is_empty())
                                    .on_click(cx.listener(|this, _, _, cx| this.clear_queue(cx))),
                            ),
                    ),
            )
            .child(div().px(px(16.)).pt(px(8.)).pb(px(10.)).child(batch))
            .child(columns)
            .child(list);

        v_flex()
            .flex_1()
            .min_h(px(0.))
            .gap(px(14.))
            .child(metrics)
            .child(card)
            .into_any_element()
    }

    fn render_login_page(&mut self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let header = page_header(
            "登录",
            "使用 B 站 App 扫码登录；登录状态与会员信息只通过 nav 接口检测。",
            theme,
            div().into_any_element(),
        );
        let logged = self.account.logged_in;
        let (account_state, account_color) = if self.account_checking {
            ("检测中…", theme.amber)
        } else if logged {
            ("已登录", theme.green)
        } else {
            ("未登录", theme.faint)
        };
        let membership_color = if self.account.membership == "大会员" {
            theme.amber
        } else if self.account.membership == "普通用户" {
            theme.cyan
        } else {
            theme.faint
        };
        let membership_label = if logged
            && self.account.membership == "大会员"
            && !self.account.vip_label.trim().is_empty()
        {
            self.account.vip_label.clone()
        } else {
            self.account.membership.clone()
        };
        let (cookie, _) = bili::read_cookie(&self.home, &self.config);
        let can_logout = logged || !cookie.is_empty();

        let account_summary = h_flex()
            .gap(px(14.))
            .items_center()
            .child(
                div()
                    .w(px(62.))
                    .h(px(62.))
                    .rounded(px(18.))
                    .bg(if logged {
                        theme.accent.opacity(0.16)
                    } else {
                        theme.card_alt
                    })
                    .border_1()
                    .border_color(if logged { theme.accent } else { theme.stroke })
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .text_size(px(25.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(if logged { theme.accent } else { theme.faint })
                            .child(self.account.avatar_initial()),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(5.))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(9.))
                            .child(txt(
                                self.account.display_name().to_string(),
                                22.,
                                theme.ink,
                                FontWeight::BOLD,
                            ))
                            .child(pill(&membership_label, membership_color)),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(txt(
                                if self.account.mid.is_empty() {
                                    "UID —".to_string()
                                } else {
                                    format!("UID {}", self.account.mid)
                                },
                                12.5,
                                theme.muted,
                                FontWeight::MEDIUM,
                            ))
                            .child(dot(theme.faint))
                            .child(txt(
                                if let Some(level) = self.account.level {
                                    format!("LV{level}")
                                } else {
                                    "等级 —".to_string()
                                },
                                11.5,
                                theme.faint,
                                FontWeight::NORMAL,
                            )),
                    )
                    .child(txt(
                        if logged && !self.account.source.is_empty() {
                            format!("凭证来源 · {}", self.account.source)
                        } else {
                            "扫码登录，或在「设置 → 凭证与外观」中填写 Cookie".to_string()
                        },
                        11.,
                        theme.faint,
                        FontWeight::NORMAL,
                    )),
            );

        let actions = h_flex()
            .items_center()
            .gap(px(8.))
            .child(
                Button::new("login-check")
                    .primary()
                    .icon(IconName::RefreshCw)
                    .label(if self.account_checking {
                        "正在检测…"
                    } else {
                        "检测登录状态"
                    })
                    .disabled(self.account_checking)
                    .on_click(cx.listener(|this, _, _, cx| this.check_login_async(cx))),
            )
            .child(
                Button::new("login-logout")
                    .danger()
                    .outline()
                    .icon(IconName::LogOut)
                    .label("退出登录")
                    .disabled(!can_logout)
                    .on_click(cx.listener(|this, _, _, cx| this.logout(cx))),
            )
            .child(div().flex_1())
            .child(
                h_flex()
                    .items_center()
                    .gap(px(6.))
                    .child(dot(account_color))
                    .child(txt(account_state, 11.5, account_color, FontWeight::MEDIUM)),
            );

        let error_line: AnyElement = if !logged && !self.account.error.is_empty() {
            v_flex()
                .gap(px(3.))
                .p(px(10.))
                .rounded(px(8.))
                .bg(theme.amber.opacity(0.1))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            Icon::new(IconName::CircleAlert)
                                .text_color(theme.amber)
                                .size_4(),
                        )
                        .child(txt("检测说明", 11.5, theme.amber, FontWeight::MEDIUM)),
                )
                .child(txt(
                    util::trim_text(&self.account.error, 180),
                    10.5,
                    theme.muted,
                    FontWeight::NORMAL,
                ))
                .into_any_element()
        } else {
            div().into_any_element()
        };

        let details_header = h_flex()
            .items_center()
            .justify_between()
            .child(
                h_flex()
                    .items_center()
                    .gap(px(7.))
                    .child(
                        Icon::new(IconName::Terminal)
                            .text_color(theme.accent)
                            .size_4(),
                    )
                    .child(txt("接口返回与判断", 13., theme.ink, FontWeight::SEMIBOLD)),
            )
            .child(
                Button::new("login-json-toggle")
                    .ghost()
                    .small()
                    .label(if self.show_login_json {
                        "简洁日志"
                    } else {
                        "显示完整 JSON"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_login_json = !this.show_login_json;
                        cx.notify();
                    })),
            );
        let details_body: AnyElement = if self.show_login_json {
            let lines: Vec<AnyElement> = if self.account.detail.trim().is_empty() {
                vec![txt("尚无接口返回", 11., theme.faint, FontWeight::NORMAL).into_any_element()]
            } else {
                self.account
                    .detail
                    .lines()
                    .map(|line| {
                        txt(line.to_string(), 11., theme.muted, FontWeight::NORMAL)
                            .font_family("Cascadia Mono")
                            .into_any_element()
                    })
                    .collect()
            };
            v_flex()
                .id("login-json-scroll")
                .flex_1()
                .min_h(px(140.))
                .overflow_y_scroll()
                .gap(px(2.))
                .p(px(11.))
                .rounded(px(9.))
                .bg(theme.input)
                .border_1()
                .border_color(theme.stroke)
                .children(lines)
                .into_any_element()
        } else {
            let mut lines: Vec<AnyElement> = self
                .account
                .lines
                .iter()
                .map(|line| {
                    txt(line.clone(), 12., theme.muted, FontWeight::NORMAL)
                        .font_family("Cascadia Mono")
                        .into_any_element()
                })
                .collect();
            if lines.is_empty() {
                lines.push(
                    txt(
                        "未找到有效 Cookie，扫码登录后会在这里显示关键返回字段",
                        11.,
                        theme.faint,
                        FontWeight::NORMAL,
                    )
                    .into_any_element(),
                );
            }
            v_flex()
                .gap(px(5.))
                .p(px(12.))
                .rounded(px(9.))
                .bg(theme.input)
                .border_1()
                .border_color(theme.stroke)
                .children(lines)
                .child(
                    h_flex()
                        .pt(px(4.))
                        .items_center()
                        .gap(px(6.))
                        .child(
                            Icon::new(if logged {
                                IconName::CircleCheck
                            } else {
                                IconName::CircleAlert
                            })
                            .size_4()
                            .text_color(if logged {
                                theme.green
                            } else {
                                theme.amber
                            }),
                        )
                        .child(txt(
                            format!("判断结果：{}", self.account.judgment),
                            12.,
                            if logged { theme.green } else { theme.amber },
                            FontWeight::MEDIUM,
                        )),
                )
                .into_any_element()
        };

        let account_card = v_flex()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .rounded(px(14.))
            .bg(theme.card)
            .border_1()
            .border_color(theme.stroke)
            .p(px(18.))
            .gap(px(14.))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(8.))
                    .child(Icon::new(IconName::ShieldCheck).text_color(theme.accent))
                    .child(txt("账号状态", 14., theme.ink, FontWeight::SEMIBOLD)),
            )
            .child(account_summary)
            .child(actions)
            .child(error_line)
            .child(div().h(px(1.)).w_full().bg(theme.stroke))
            .child(details_header)
            .child(details_body);

        let (qr_status_label, qr_status_color) = match self.login_status.as_str() {
            "loading" => ("正在获取", theme.amber),
            "waiting" => ("等待扫码", theme.accent),
            "scanned" => ("已扫码", theme.violet),
            "success" => ("登录成功", theme.green),
            "failed" => ("需要刷新", theme.danger),
            _ => ("未开始", theme.faint),
        };
        let qr_panel: AnyElement = if !self.qr_url.is_empty()
            && (self.login_status == "waiting" || self.login_status == "scanned")
        {
            render_qr(&self.qr_url, theme)
        } else if self.login_status == "success" {
            v_flex()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .child(
                    Icon::new(IconName::CircleCheck)
                        .size_10()
                        .text_color(theme.green),
                )
                .child(txt("登录成功", 14., theme.green, FontWeight::SEMIBOLD))
                .into_any_element()
        } else if self.login_status == "failed" {
            v_flex()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .child(
                    Icon::new(IconName::CircleX)
                        .size_10()
                        .text_color(theme.danger),
                )
                .child(txt("二维码不可用", 13., theme.danger, FontWeight::SEMIBOLD))
                .into_any_element()
        } else if self.login_status == "loading" {
            v_flex()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .child(spinning_loader(theme.amber, 40.))
                .child(txt("正在获取二维码…", 12., theme.muted, FontWeight::NORMAL))
                .into_any_element()
        } else {
            v_flex()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .child(
                    Icon::new(IconName::QrCode)
                        .size_10()
                        .text_color(theme.faint),
                )
                .child(txt(
                    if logged {
                        "账号已登录"
                    } else {
                        "点击下方按钮获取二维码"
                    },
                    12.,
                    theme.muted,
                    FontWeight::NORMAL,
                ))
                .into_any_element()
        };
        let qr_box = div()
            .w(px(240.))
            .h(px(240.))
            .rounded(px(14.))
            .bg(theme.card_alt)
            .border_1()
            .border_color(theme.stroke)
            .flex()
            .items_center()
            .justify_center()
            .child(qr_panel);
        let qr_message = if self.login_message.trim().is_empty() {
            if logged {
                "账号已登录。如需切换账号，可重新获取二维码。".to_string()
            } else {
                "点击「获取登录二维码」，使用 B 站 App 扫码并确认登录。".to_string()
            }
        } else {
            self.login_message.clone()
        };
        let qr_button_label = match self.login_status.as_str() {
            "waiting" | "scanned" => "刷新二维码",
            "loading" => "正在获取…",
            _ => "获取登录二维码",
        };
        let qr_card = v_flex()
            .w(px(410.))
            .flex_shrink_0()
            .min_h(px(0.))
            .rounded(px(14.))
            .bg(theme.card)
            .border_1()
            .border_color(theme.stroke)
            .p(px(18.))
            .gap(px(11.))
            .items_center()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(Icon::new(IconName::QrCode).text_color(theme.accent))
                            .child(txt("扫码登录", 14., theme.ink, FontWeight::SEMIBOLD)),
                    )
                    .child(pill(qr_status_label, qr_status_color)),
            )
            .child(qr_box)
            .child(
                div()
                    .w_full()
                    .child(txt(qr_message, 12., theme.muted, FontWeight::NORMAL).text_center()),
            )
            .child(
                Button::new("login-start")
                    .primary()
                    .icon(IconName::QrCode)
                    .label(qr_button_label)
                    .disabled(self.login_status == "loading")
                    .w_full()
                    .on_click(cx.listener(|this, _, _, cx| this.start_login_async(cx))),
            )
            .child(div().h(px(1.)).w_full().bg(theme.stroke))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(6.))
                    .child(txt("使用说明", 12., theme.muted, FontWeight::MEDIUM))
                    .child(txt(
                        "1. 使用 B 站手机客户端的「扫一扫」扫描上方二维码。",
                        11.,
                        theme.faint,
                        FontWeight::NORMAL,
                    ))
                    .child(txt(
                        "2. 在手机上点击「确认登录」，等待状态变为已扫码并完成登录。",
                        11.,
                        theme.faint,
                        FontWeight::NORMAL,
                    ))
                    .child(txt(
                        "3. 登录凭证写入 BBDown.data；设置页 Cookie 也会用于检测。",
                        11.,
                        theme.faint,
                        FontWeight::NORMAL,
                    )),
            );

        v_flex()
            .flex_1()
            .min_h(px(0.))
            .gap(px(14.))
            .child(header)
            .child(
                h_flex()
                    .flex_1()
                    .min_h(px(0.))
                    .gap(px(14.))
                    .items_stretch()
                    .child(account_card)
                    .child(qr_card),
            )
            .into_any_element()
    }

    fn render_statusbar(&self, theme: Palette) -> AnyElement {
        let busy = self.busy();
        let state = if self.stopping {
            "正在停止".to_string()
        } else if busy {
            format!("下载中 {}%", self.active_progress)
        } else if self.account_checking {
            "正在检测登录".to_string()
        } else {
            "本地就绪".to_string()
        };
        let state_color = if busy || self.account_checking {
            theme.amber
        } else {
            theme.green
        };
        let bbdown_ok = bbdown::available(&self.home);
        let ffmpeg_ok = self.config.ffmpeg_path(&self.home).is_file();
        h_flex()
            .h(px(34.))
            .px(px(18.))
            .items_center()
            .justify_between()
            .border_t_1()
            .border_color(theme.stroke)
            .child(h_flex().items_center().gap(px(7.)).child(txt(
                format!("BiliDownloader v{APP_VERSION}"),
                11.,
                theme.faint,
                FontWeight::NORMAL,
            )))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(7.))
                    .child(dot(state_color))
                    .child(txt(state, 11., theme.muted, FontWeight::NORMAL))
                    .child(dot(theme.faint))
                    .child(dot(if bbdown_ok { theme.green } else { theme.danger }))
                    .child(txt(
                        if bbdown_ok {
                            "BBDown 已就绪"
                        } else {
                            "缺少 BBDown.exe"
                        },
                        11.,
                        if bbdown_ok { theme.muted } else { theme.danger },
                        FontWeight::NORMAL,
                    ))
                    .child(dot(if ffmpeg_ok { theme.green } else { theme.amber }))
                    .child(txt(
                        if ffmpeg_ok {
                            "ffmpeg 可用"
                        } else {
                            "ffmpeg 缺失（MP3 不可用）"
                        },
                        11.,
                        if ffmpeg_ok { theme.muted } else { theme.amber },
                        FontWeight::NORMAL,
                    )),
            )
            .into_any_element()
    }
}

impl AppView {
    fn render_settings_page(&mut self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let header = page_header(
            "设置",
            "设置写入注册表 HKCU\\Software\\AnMokkk_Studio\\BiliDownloader；修改后点击「保存设置」。",
            theme,
            Button::new("settings-save")
                .primary()
                .icon(IconName::Save)
                .label("保存设置")
                .on_click(cx.listener(|this, _, window, cx| this.save_settings(window, cx)))
                .into_any_element(),
        );
        let side = self.render_settings_subnav(theme, cx);
        let body = self.render_settings_body(theme, cx);
        v_flex()
            .flex_1()
            .min_h(px(0.))
            .gap(px(14.))
            .child(header)
            .child(
                h_flex()
                    .flex_1()
                    .min_h(px(0.))
                    .gap(px(16.))
                    .items_stretch()
                    .child(side)
                    .child(body),
            )
            .into_any_element()
    }

    fn render_settings_subnav(&mut self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let items = SettingsSection::ALL.map(|section| {
            let index = section.index();
            self.settings_nav
                .item(index, section.label(), section.icon(), false, theme)
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if *hovered && !cx.reduce_motion() {
                        this.settings_nav.icons[index].trigger();
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _, _, cx| this.set_settings_section(section, cx)))
        });
        self.settings_nav.secondary_track("设置分类", items, theme)
    }

    fn render_settings_body(&mut self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let content: AnyElement = match self.settings_section {
            SettingsSection::Paths => {
                let rows = vec![
                    Self::path_input_row(
                        "work-pick",
                        "下载目录",
                        "传给 BBDown 的 --work-dir；留空时便携版使用系统视频目录的 BiliDownloaders，普通版使用程序目录的 Downloads。",
                        &self.work_input,
                        SettingField::WorkDir,
                        theme,
                        cx,
                    ),
                    Self::path_input_row(
                        "output-pick",
                        "完成后归集目录",
                        "下载成功后，把本次产生的新媒体文件移动到这里；留空表示与下载目录相同。",
                        &self.output_input,
                        SettingField::OutputDir,
                        theme,
                        cx,
                    ),
                    Self::path_input_row(
                        "ffmpeg-pick",
                        "ffmpeg.exe",
                        "用于 MP3 转码与混流；留空时自动使用内置工具或程序目录的 ffmpeg.exe。",
                        &self.ffmpeg_input,
                        SettingField::Ffmpeg,
                        theme,
                        cx,
                    ),
                    Self::path_input_row(
                        "aria2c-pick",
                        "aria2c.exe",
                        "可选。留空时自动使用内置工具或程序目录的 aria2c.exe。",
                        &self.aria2c_input,
                        SettingField::Aria2c,
                        theme,
                        cx,
                    ),
                ];
                v_flex()
                    .gap(px(12.))
                    .child(section_card(
                        "路径与工具",
                        "下载、归集和转码相关的本地路径。支持绝对路径；建议使用尽量短且可写的目录。",
                        theme,
                        rows,
                    ))
                    .child(
                        info_card(
                            "路径解析顺序",
                            "便携版留空时默认使用系统视频目录的 BiliDownloaders 和临时解压的内置工具；普通版回退到程序目录。",
                            theme,
                        )
                    )
                    .into_any_element()
            }
            SettingsSection::Download => {
                let engine = vec![
                    Self::switch_row(
                        "cfg-use-aria2c",
                        "使用 aria2c 多线程下载",
                        "默认关闭，使用 BBDown 内置下载器更稳定；启用后向 BBDown 传入 --use-aria2c 与下方的 aria2c 参数。",
                        self.config.use_aria2c,
                        false,
                        theme,
                        cx,
                        |this, checked, _| this.config.use_aria2c = checked,
                    ),
                    Self::input_row(
                        "aria2c 参数",
                        "作为 --aria2c-args 传给 BBDown，例如 -x16 -s16 -j16 -k5M。",
                        &self.aria2_args_input,
                        theme,
                    ),
                    Self::switch_row(
                        "cfg-multi-thread",
                        "BBDown 多线程",
                        "传入 --multi-thread，让 BBDown 并发获取视频与音频流。",
                        self.config.multi_thread,
                        false,
                        theme,
                        cx,
                        |this, checked, _| this.config.multi_thread = checked,
                    ),
                ];
                let quality = vec![
                    Self::input_row(
                        "视频编码优先级",
                        "传给 -e，例如 hevc,avc,av1。越靠前优先级越高。",
                        &self.encoding_input,
                        theme,
                    ),
                    option_row(
                        "默认清晰度",
                        "选择「自动」时按 8K 到 360P 的顺序选择当前账号可用的最高清晰度；下载页选择「跟随全局」时使用。",
                        theme,
                        winui_select_trigger(
                            "dfn-priority-trigger",
                            &quality_priority_label(&self.config.dfn_priority),
                            self.open_select == Some(SelectKind::QualityPriority),
                            self.dfn_priority_select_bounds.clone(),
                            theme,
                            cx,
                            SelectKind::QualityPriority,
                        ),
                    ),
                    Self::switch_row(
                        "cfg-video-ascending",
                        "优先较低的视频清晰度",
                        "传入 --video-ascending（当清晰度相同时按升序偏好）。",
                        self.config.video_ascending,
                        false,
                        theme,
                        cx,
                        |this, checked, _| this.config.video_ascending = checked,
                    ),
                    Self::switch_row(
                        "cfg-audio-ascending",
                        "优先较低的音频码率",
                        "传入 --audio-ascending。",
                        self.config.audio_ascending,
                        false,
                        theme,
                        cx,
                        |this, checked, _| this.config.audio_ascending = checked,
                    ),
                    Self::switch_row(
                        "cfg-video-only",
                        "全局强制仅下载视频",
                        "覆盖单任务选项；传入 --video-only。",
                        self.config.video_only,
                        false,
                        theme,
                        cx,
                        |this, checked, _| {
                            this.config.video_only = checked;
                            if checked {
                                this.config.audio_only = false;
                            }
                        },
                    ),
                    Self::switch_row(
                        "cfg-audio-only",
                        "全局强制仅下载音频",
                        "覆盖单任务选项；传入 --audio-only，不自动执行 MP3 转码。",
                        self.config.audio_only,
                        false,
                        theme,
                        cx,
                        |this, checked, _| {
                            this.config.audio_only = checked;
                            if checked {
                                this.config.video_only = false;
                            }
                        },
                    ),
                ];
                let processing = vec![
                    Self::switch_row(
                        "cfg-skip-mux",
                        "跳过混流",
                        "传入 --skip-mux，保留分离的视频与音频流。",
                        self.config.skip_mux,
                        false,
                        theme,
                        cx,
                        |this, checked, _| this.config.skip_mux = checked,
                    ),
                    Self::switch_row(
                        "cfg-skip-subtitle",
                        "跳过字幕",
                        "传入 --skip-subtitle。",
                        self.config.skip_subtitle,
                        false,
                        theme,
                        cx,
                        |this, checked, _| this.config.skip_subtitle = checked,
                    ),
                    Self::switch_row(
                        "cfg-skip-cover",
                        "跳过封面",
                        "传入 --skip-cover。",
                        self.config.skip_cover,
                        false,
                        theme,
                        cx,
                        |this, checked, _| this.config.skip_cover = checked,
                    ),
                    Self::switch_row(
                        "cfg-skip-ai",
                        "跳过 AI 音轨与摘要",
                        "传入 --skip-ai（默认开启，避免额外生成 AI 内容）。",
                        self.config.skip_ai,
                        false,
                        theme,
                        cx,
                        |this, checked, _| this.config.skip_ai = checked,
                    ),
                    Self::switch_row(
                        "cfg-danmaku",
                        "下载弹幕",
                        "传入 --download-danmaku；MP3 单任务会自动关闭。",
                        self.config.download_danmaku,
                        false,
                        theme,
                        cx,
                        |this, checked, _| this.config.download_danmaku = checked,
                    ),
                    Self::switch_row(
                        "cfg-archives",
                        "保存归档信息",
                        "传入 --save-archives-to-file，额外保存视频、音频与字幕信息。",
                        self.config.save_archives,
                        false,
                        theme,
                        cx,
                        |this, checked, _| this.config.save_archives = checked,
                    ),
                ];
                let naming = vec![
                    Self::input_row(
                        "单 P 文件名模板",
                        "传给 --file-pattern；留空使用 BBDown 默认模板。",
                        &self.file_pattern_input,
                        theme,
                    ),
                    Self::input_row(
                        "多 P 文件名模板",
                        "传给 --multi-file-pattern；留空使用 BBDown 默认模板。",
                        &self.multi_pattern_input,
                        theme,
                    ),
                ];
                v_flex()
                    .gap(px(12.))
                    .child(section_card(
                        "下载引擎",
                        "控制 aria2c 与 BBDown 内置下载器的行为。",
                        theme,
                        engine,
                    ))
                    .child(section_card(
                        "清晰度与编码",
                        "传给 BBDown 的清晰度、编码与升序偏好。高画质是否可用由账号权限与片源决定。",
                        theme,
                        quality,
                    ))
                    .child(section_card(
                        "处理选项",
                        "控制字幕、封面、弹幕、AI 音轨与混流。",
                        theme,
                        processing,
                    ))
                    .child(section_card(
                        "文件名模板",
                        "与 BBDown 的 --file-pattern / --multi-file-pattern 对应。",
                        theme,
                        naming,
                    ))
                    .into_any_element()
            }
            SettingsSection::Network => {
                let interfaces = vec![
                    Self::switch_row(
                        "cfg-tv-api",
                        "使用 TV 接口",
                        "传入 --use-tv-api；部分内容可获取更高码率。",
                        self.config.use_tv_api,
                        false,
                        theme,
                        cx,
                        |this, checked, _| this.config.use_tv_api = checked,
                    ),
                    Self::switch_row(
                        "cfg-app-api",
                        "使用 APP 接口",
                        "传入 --use-app-api。",
                        self.config.use_app_api,
                        false,
                        theme,
                        cx,
                        |this, checked, _| this.config.use_app_api = checked,
                    ),
                    Self::switch_row(
                        "cfg-intl-api",
                        "使用国际版接口",
                        "传入 --use-intl-api。",
                        self.config.use_intl_api,
                        false,
                        theme,
                        cx,
                        |this, checked, _| this.config.use_intl_api = checked,
                    ),
                    Self::switch_row(
                        "cfg-force-http",
                        "强制 HTTP",
                        "传入 --force-http。",
                        self.config.force_http,
                        false,
                        theme,
                        cx,
                        |this, checked, _| this.config.force_http = checked,
                    ),
                    Self::switch_row(
                        "cfg-allow-pcdn",
                        "允许 PCDN",
                        "传入 --allow-pcdn。",
                        self.config.allow_pcdn,
                        false,
                        theme,
                        cx,
                        |this, checked, _| this.config.allow_pcdn = checked,
                    ),
                ];
                let advanced = vec![
                    Self::input_row(
                        "分 P 下载间隔（秒）",
                        "传给 --delay-per-page；0 或留空表示不等待。",
                        &self.delay_input,
                        theme,
                    ),
                    Self::input_row(
                        "普通视频 Host",
                        "传给 --host；留空使用默认接口。",
                        &self.host_input,
                        theme,
                    ),
                    Self::input_row(
                        "番剧 / 剧集 Host",
                        "传给 --ep-host。",
                        &self.ep_host_input,
                        theme,
                    ),
                    Self::input_row(
                        "地区（area）",
                        "传给 --area，例如 hk。部分海外番剧需要指定地区。",
                        &self.area_input,
                        theme,
                    ),
                    Self::input_row(
                        "语言（language）",
                        "传给 --language。",
                        &self.language_input,
                        theme,
                    ),
                    Self::input_row(
                        "自定义 User-Agent",
                        "传给 --user-agent；留空使用默认值。",
                        &self.ua_input,
                        theme,
                    ),
                    Self::input_row(
                        "UPOS Host",
                        "传给 --upos-host，用于指定音频/视频流 CDN。",
                        &self.upos_input,
                        theme,
                    ),
                ];
                let update_card = self.render_update_channel_card(theme, cx);
                v_flex()
                    .gap(px(12.))
                    .child(update_card)
                    .child(section_card(
                        "接口开关",
                        "直接把对应参数传给 BBDown，不会改变登录检测接口。",
                        theme,
                        interfaces,
                    ))
                    .child(section_card(
                        "高级网络",
                        "仅在默认接口不可用或需要特定地区时填写；留空即可。",
                        theme,
                        advanced,
                    ))
                    .into_any_element()
            }
            SettingsSection::Credentials => {
                let credentials = vec![
                    Self::input_row_wide(
                        "Cookie",
                        "扫码登录写入 BBDown.data，且优先于这里；此处适合粘贴已有 Cookie。保存后会重新检测登录状态。",
                        &self.cookie_input,
                        true,
                        theme,
                    ),
                    Self::input_row_wide(
                        "Access Token",
                        "传入 --access-token；仅在使用 TV / APP 接口并拥有 Token 时需要。",
                        &self.token_input,
                        true,
                        theme,
                    ),
                ];
                let light_accent = accent_color(&self.config, false);
                let dark_accent = accent_color(&self.config, true);
                let theme_cards = h_flex()
                    .w_full()
                    .gap(px(10.))
                    .child(winui_theme_card(
                        "theme-light",
                        "浅色",
                        self.config.appearance_mode.eq_ignore_ascii_case("Light"),
                        mini_theme_preview(false, light_accent, false),
                        theme,
                        cx,
                        |this, cx| this.apply_theme_mode("Light", cx),
                    ))
                    .child(winui_theme_card(
                        "theme-dark",
                        "深色",
                        self.config.appearance_mode.eq_ignore_ascii_case("Dark"),
                        mini_theme_preview(true, dark_accent, false),
                        theme,
                        cx,
                        |this, cx| this.apply_theme_mode("Dark", cx),
                    ))
                    .child(winui_theme_card(
                        "theme-system",
                        "跟随系统",
                        self.config.appearance_mode.eq_ignore_ascii_case("System"),
                        h_flex()
                            .size_full()
                            .child(div().flex_1().h_full().child(mini_theme_preview(
                                false,
                                light_accent,
                                true,
                            )))
                            .child(div().flex_1().h_full().child(mini_theme_preview(
                                true,
                                dark_accent,
                                true,
                            )))
                            .into_any_element(),
                        theme,
                        cx,
                        |this, cx| this.apply_theme_mode("System", cx),
                    ));

                let accent_trigger = winui_select_trigger(
                    "accent-source-trigger",
                    if self.config.accent_follow_system {
                        "跟随 Windows"
                    } else {
                        "手动选择"
                    },
                    self.open_select == Some(SelectKind::AccentSource),
                    self.accent_select_bounds.clone(),
                    theme,
                    cx,
                    SelectKind::AccentSource,
                );
                let selected_preset = closest_accent_preset(&self.config, self.dark);
                let mut swatches: Vec<AnyElement> = Vec::new();
                for preset in ACCENT_PRESETS {
                    let preset_id = preset.id;
                    let selected = selected_preset == Some(preset.id);
                    swatches.push(winui_accent_swatch(
                        &format!("accent-{}", preset.id),
                        preset.label,
                        preset.color(self.dark),
                        selected,
                        theme,
                        cx,
                        move |this, cx| this.set_accent_preset(preset_id, cx),
                    ));
                }
                let current_accent = accent_color(&self.config, self.dark);
                let fps_fixed = configured_motion_fps(&self.config.fps_limit);
                let fps_effective = self.effective_motion_fps();
                let fps_trigger = winui_select_trigger(
                    "frame-rate-trigger",
                    &match fps_fixed {
                        Some(value) => format!("{value} fps（固定）"),
                        None => format!("自动（{:.0} Hz）", self.display_hz.round()),
                    },
                    self.open_select == Some(SelectKind::FrameRate),
                    self.fps_select_bounds.clone(),
                    theme,
                    cx,
                    SelectKind::FrameRate,
                );
                let fps_rows = vec![
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(16.))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w(px(0.))
                                .gap(px(3.))
                                .child(txt(
                                    "显示器刷新率",
                                    13.,
                                    theme.ink,
                                    FontWeight::MEDIUM,
                                ))
                                .child(txt(
                                    "自动读取窗口所在显示器的刷新率；更换显示器或刷新率变化后自动跟随。",
                                    11.,
                                    theme.faint,
                                    FontWeight::NORMAL,
                                )),
                        )
                        .child(pill(
                            &format!("{:.0} Hz", self.display_hz.round()),
                            theme.accent,
                        ))
                        .into_any_element(),
                    option_row(
                        "动效帧率上限",
                        "默认自动跟随显示器刷新率；也可以固定为常用上限，选择后立即生效并保存。",
                        theme,
                        fps_trigger,
                    ),
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(16.))
                        .child(txt(
                            format!(
                                "当前有效动效帧率：{fps_effective} fps（{}）",
                                if fps_fixed.is_some() {
                                    "固定上限"
                                } else {
                                    "自动跟随显示器"
                                }
                            ),
                            11.5,
                            theme.muted,
                            FontWeight::NORMAL,
                        ))
                        .child(txt(
                            format!("范围 {MOTION_FPS_MIN}–{MOTION_FPS_MAX} fps"),
                            11.,
                            theme.faint,
                            FontWeight::NORMAL,
                        ))
                        .into_any_element(),
                ];
                let appearance_rows = vec![
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(
                            v_flex()
                                .gap(px(3.))
                                .child(txt("主题", 13., theme.ink, FontWeight::MEDIUM))
                                .child(txt(
                                    "选择应用外观；切换后立即应用并保存。",
                                    11.,
                                    theme.faint,
                                    FontWeight::NORMAL,
                                )),
                        )
                        .child(pill(
                            match self.config.appearance_mode.to_ascii_lowercase().as_str() {
                                "light" => "浅色",
                                "dark" => "深色",
                                _ => "跟随系统",
                            },
                            theme.accent,
                        ))
                        .into_any_element(),
                    theme_cards.into_any_element(),
                    div().h(px(1.)).w_full().bg(theme.stroke).into_any_element(),
                    option_row(
                        "强调色来源",
                        "手动选择预设颜色，或读取 Windows 系统强调色。",
                        theme,
                        accent_trigger,
                    ),
                    h_flex()
                        .w_full()
                        .gap(px(2.))
                        .flex_wrap()
                        .children(swatches)
                        .into_any_element(),
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .w(px(30.))
                                .h(px(18.))
                                .rounded(px(4.))
                                .bg(current_accent)
                                .border_1()
                                .border_color(theme.stroke),
                        )
                        .child(txt(
                            format!(
                                "当前强调色：{} · {}",
                                accent_name(&self.config),
                                accent_hex(current_accent)
                            ),
                            11.5,
                            theme.muted,
                            FontWeight::NORMAL,
                        ))
                        .child(pill(
                            if self.config.accent_follow_system {
                                "Windows 系统"
                            } else {
                                "自定义主题色"
                            },
                            theme.accent,
                        ))
                        .into_any_element(),
                ];

                let log_trigger = winui_select_trigger(
                    "log-level-trigger",
                    if self.config.log_level.eq_ignore_ascii_case("detail") {
                        "详细"
                    } else {
                        "简洁"
                    },
                    self.open_select == Some(SelectKind::LogLevel),
                    self.log_select_bounds.clone(),
                    theme,
                    cx,
                    SelectKind::LogLevel,
                );
                let log_rows = vec![option_row(
                    "登录检测日志",
                    "简洁模式只展示关键字段与判断结果；完整接口 JSON 仍可在登录页手动展开。",
                    theme,
                    log_trigger,
                )];
                v_flex()
                    .gap(px(12.))
                    .child(section_card(
                        "主题和颜色",
                        "WinUI 风格的主题卡片与强调色设置；选择后立即应用并保存到注册表。",
                        theme,
                        appearance_rows,
                    ))
                    .child(section_card(
                        "界面与动效",
                        "动效帧率会随显示器刷新率自动选择，也可固定上限；调整后立即生效。",
                        theme,
                        fps_rows,
                    ))
                    .child(section_card(
                        "凭证",
                        "凭证仅保存在本机，不会上传到任何第三方服务；保存设置后立即生效。",
                        theme,
                        credentials,
                    ))
                    .child(section_card(
                        "日志",
                        "控制登录检测结果的默认展示密度。",
                        theme,
                        log_rows,
                    ))
                    .into_any_element()
            }
        };
        let content =
            entrance_animated(div().child(content), "settings-enter", &self.settings_enter);
        v_flex()
            .id("settings-scroll")
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .overflow_y_scroll()
            .child(content)
            .into_any_element()
    }

    fn switch_row<F>(
        id: &str,
        title: &str,
        desc: &str,
        checked: bool,
        disabled: bool,
        theme: Palette,
        cx: &mut Context<Self>,
        on_change: F,
    ) -> AnyElement
    where
        F: Fn(&mut AppView, bool, &mut Context<AppView>) + 'static,
    {
        let switch = Switch::new(SharedString::from(id.to_string()))
            .checked(checked)
            .disabled(disabled)
            .on_change(cx.listener(move |this, checked, _, cx| {
                on_change(this, *checked, cx);
                cx.notify();
            }));
        option_row(title, desc, theme, switch.into_any_element())
    }

    fn input_row(
        title: &str,
        desc: &str,
        input: &Entity<InputState>,
        theme: Palette,
    ) -> AnyElement {
        option_row(
            title,
            desc,
            theme,
            div()
                .w(px(460.))
                .flex_shrink_0()
                .child(Input::new(input).w_full())
                .into_any_element(),
        )
    }

    fn input_row_wide(
        title: &str,
        desc: &str,
        input: &Entity<InputState>,
        masked: bool,
        theme: Palette,
    ) -> AnyElement {
        let _ = masked;
        option_row(
            title,
            desc,
            theme,
            div()
                .w(px(520.))
                .flex_shrink_0()
                .child(Input::new(input).w_full())
                .into_any_element(),
        )
    }

    fn path_input_row(
        id: &str,
        title: &str,
        desc: &str,
        input: &Entity<InputState>,
        field: SettingField,
        theme: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        v_flex()
            .gap(px(6.))
            .child(txt(title.to_string(), 13., theme.ink, FontWeight::MEDIUM))
            .child(txt(desc.to_string(), 11., theme.faint, FontWeight::NORMAL))
            .child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child(Input::new(input).w_full()),
                    )
                    .child(
                        Button::new(SharedString::from(id.to_string()))
                            .outline()
                            .small()
                            .icon(IconName::FolderOpen)
                            .label("浏览…")
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.pick_setting(field, cx)),
                            ),
                    ),
            )
            .into_any_element()
    }
}

impl AppView {
    /// 设置页“网络与接口”中的更新通道卡片：切换检测通道并测试国内镜像。
    fn render_update_channel_card(&mut self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let channel = self.config.update_channel();
        let channel_trigger = winui_select_trigger(
            "update-channel-trigger",
            channel.label(),
            self.open_select == Some(SelectKind::UpdateChannel),
            self.update_channel_select_bounds.clone(),
            theme,
            cx,
            SelectKind::UpdateChannel,
        );
        let mut rows: Vec<AnyElement> = vec![
            option_row(
                "当前通道",
                "GitHub Raw（备用）或 GitHub 国内镜像（默认）；切换后立即保存并重新检测更新。",
                theme,
                channel_trigger,
            ),
            option_row(
                "国内镜像测速",
                "测试各 GitHub 国内镜像的可用性与延迟，并选择最快镜像；切回国内镜像后会立即重新检测更新。",
                theme,
                Button::new("update-mirror-test")
                    .ghost()
                    .small()
                    .icon(IconName::RefreshCw)
                    .label(if self.mirror_testing {
                        "测速中…"
                    } else {
                        "重新测速"
                    })
                    .disabled(self.mirror_testing)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let fetch_after =
                            this.config.update_channel() == UpdateChannel::GithubMirror;
                        this.start_mirror_test_async(fetch_after, false, cx);
                    }))
                    .into_any_element(),
            ),
        ];
        if self.mirror_tests.is_empty() {
            rows.push(
                txt(
                    if self.mirror_testing {
                        "正在并行测试各镜像的可用性与延迟…"
                    } else {
                        "尚未测速。首次启动会自动测速，也可以点击「重新测速」检测当前网络下各镜像的延迟。"
                    },
                    11.,
                    theme.faint,
                    FontWeight::NORMAL,
                )
                .into_any_element(),
            );
        } else {
            for result in &self.mirror_tests {
                let selected = result.id == self.config.update_mirror;
                let latency = result
                    .latency_ms
                    .map(|latency| format!("{latency} ms"))
                    .unwrap_or_else(|| "失败".into());
                let color = if result.latency_ms.is_some() {
                    theme.green
                } else {
                    theme.danger
                };
                let id = result.id.clone();
                rows.push(
                    h_flex()
                        .id(SharedString::from(format!("mirror-option-{}", result.id)))
                        .w_full()
                        .h(px(32.))
                        .px(px(8.))
                        .items_center()
                        .justify_between()
                        .gap(px(10.))
                        .rounded(px(4.))
                        .bg(if selected {
                            theme.control_checked
                        } else {
                            theme.transparent
                        })
                        .hover(move |style| {
                            style.bg(if selected {
                                theme.control_checked
                            } else {
                                theme.hover
                            })
                        })
                        .active(move |style| style.bg(theme.press))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_update_mirror(&id, cx);
                        }))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(7.))
                                .child(div().size(px(7.)).rounded_full().bg(if selected {
                                    theme.accent
                                } else {
                                    color
                                }))
                                .child(txt(
                                    result.label.clone(),
                                    12.,
                                    theme.ink,
                                    FontWeight::NORMAL,
                                )),
                        )
                        .child(txt(
                            if selected {
                                format!("{latency} · 当前")
                            } else {
                                latency
                            },
                            11.,
                            color,
                            FontWeight::MEDIUM,
                        ))
                        .into_any_element(),
                );
            }
        }
        section_card(
            "更新通道",
            "在这里切换更新检测通道并测试国内镜像；关于页只保留版本信息。",
            theme,
            rows,
        )
    }

    fn render_about_page(&mut self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let header = page_header(
            "关于",
            "BiliDownloader 的桌面界面、公告、运行环境与更新。",
            theme,
            div().into_any_element(),
        );
        let support = Button::new("about-support")
            .primary()
            .icon(IconName::Heart)
            .label("支持项目")
            .on_click(cx.listener(|this, _, _, cx| {
                match util::open_url(SUPPORT_URL) {
                    Ok(()) => this.status_message = "已在浏览器打开支持项目页面".into(),
                    Err(error) => this.status_message = error,
                }
                cx.notify();
            }));
        let github = Button::new("about-github")
            .outline()
            .icon(IconName::Github)
            .label("GitHub 仓库")
            .on_click(cx.listener(|this, _, _, cx| {
                match util::open_url(PROJECT_URL) {
                    Ok(()) => this.status_message = "已在浏览器打开项目仓库".into(),
                    Err(error) => this.status_message = error,
                }
                cx.notify();
            }));
        let check_update = Button::new("about-check-update")
            .outline()
            .icon(IconName::RefreshCw)
            .loading(self.remote_loading)
            .loading_icon(IconName::RefreshCw)
            .label(if self.remote_loading {
                "检查中…"
            } else {
                "检查更新"
            })
            .disabled(self.remote_loading)
            .on_click(cx.listener(|this, _, _, cx| this.fetch_remote_async(true, cx)));
        let brand_card = v_flex()
            .flex_shrink_0()
            .gap(px(14.))
            .p(px(18.))
            .rounded(px(14.))
            .bg(theme.card)
            .border_1()
            .border_color(theme.stroke)
            .child(
                h_flex()
                    .items_center()
                    .gap(px(14.))
                    .child(
                        div()
                            .w(px(60.))
                            .h(px(60.))
                            .rounded(px(18.))
                            .bg(theme.accent)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                Icon::new(IconName::Download)
                                    .size_8()
                                    .text_color(theme.on_accent),
                            ),
                    )
                    .child(
                        v_flex().flex_1().min_w(px(0.)).gap(px(3.)).child(
                            h_flex()
                                .items_center()
                                .gap(px(9.))
                                .child(txt("BiliDownloader", 25., theme.ink, FontWeight::BOLD))
                                .child(pill(&format!("v{APP_VERSION}"), theme.accent)),
                        ),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(support)
                            .child(github)
                            .child(check_update),
                    ),
            );

        let bbdown_ok = bbdown::available(&self.home);
        let ffmpeg_ok = self.config.ffmpeg_path(&self.home).is_file();
        let aria2c_path = self.config.aria2c_path(&self.home);
        let runtime_rows = vec![
            info_row("数据目录", &self.home.to_string_lossy(), theme),
            info_row("配置注册表", Config::registry_location(), theme),
            info_row("应用版本", &format!("{APP_VERSION}"), theme),
            info_row(
                "BBDown",
                if bbdown_ok {
                    "已就绪 · BBDown.exe"
                } else {
                    "缺失 · 请将 BBDown.exe 放在数据目录"
                },
                theme,
            ),
            info_row(
                "FFmpeg",
                if ffmpeg_ok {
                    "已就绪 · MP3 转码与混流可用"
                } else {
                    "缺失 · 仅视频/音频下载仍可作为基础模式使用"
                },
                theme,
            ),
            info_row(
                "aria2c",
                if aria2c_path.is_file() {
                    "已就绪 · 多线程下载可用"
                } else {
                    "未找到 · 将使用 BBDown 内置下载器"
                },
                theme,
            ),
        ];
        let runtime_card = section_card("运行环境", "", theme, runtime_rows);

        let mut remote_rows: Vec<AnyElement> = Vec::new();
        if self.remote_loading {
            remote_rows.push(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(px(8.))
                    .child(spinning_loader(theme.amber, 16.))
                    .child(txt(
                        "正在获取公告与版本信息…",
                        12.,
                        theme.muted,
                        FontWeight::NORMAL,
                    ))
                    .into_any_element(),
            );
        } else if !self.remote.error.is_empty() {
            remote_rows.push(
                h_flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        Icon::new(IconName::CircleAlert)
                            .text_color(theme.amber)
                            .size_4(),
                    )
                    .child(div().flex_1().min_w(px(0.)).child(txt(
                        format!("无法获取远程信息：{}", self.remote.error),
                        11.5,
                        theme.muted,
                        FontWeight::NORMAL,
                    )))
                    .into_any_element(),
            );
        } else {
            remote_rows.push(
                h_flex()
                    .items_center()
                    .gap(px(7.))
                    .child(txt("公告", 12., theme.muted, FontWeight::MEDIUM))
                    .child(pill(
                        &format!(
                            "远端版本 {}",
                            if self.remote.prog_ver.is_empty() {
                                "—"
                            } else {
                                &self.remote.prog_ver
                            }
                        ),
                        theme.accent,
                    ))
                    .into_any_element(),
            );
            remote_rows.push(multiline_label(&self.remote.ad, 12., theme.ink));
            if !self.remote.log.trim().is_empty() {
                remote_rows
                    .push(txt("更新日志", 12., theme.muted, FontWeight::MEDIUM).into_any_element());
                remote_rows.push(multiline_label(&self.remote.log, 11., theme.faint));
            }
            if self.remote.ad == "暂无公告" && self.remote.log.trim().is_empty() {
                remote_rows.push(
                    txt(
                        "当前没有新的公告或更新说明。",
                        11.,
                        theme.faint,
                        FontWeight::NORMAL,
                    )
                    .into_any_element(),
                );
            }
        }
        let remote_card = section_card("远程公告", "", theme, remote_rows);

        let update = update_status(&self.remote, APP_VERSION);
        let newer = update.available;
        let failed = !self.remote.error.is_empty();
        let mut update_rows: Vec<AnyElement> = Vec::new();
        update_rows.push(
            h_flex()
                .items_center()
                .justify_between()
                .child(txt("当前版本", 12., theme.muted, FontWeight::NORMAL))
                .child(txt(
                    format!("v{APP_VERSION}"),
                    12.,
                    theme.ink,
                    FontWeight::MEDIUM,
                ))
                .into_any_element(),
        );
        update_rows.push(
            h_flex()
                .items_center()
                .justify_between()
                .child(txt("远端版本", 12., theme.muted, FontWeight::NORMAL))
                .child(txt(
                    if self.remote.prog_ver.is_empty() {
                        "—".to_string()
                    } else {
                        format!("v{}", self.remote.prog_ver)
                    },
                    12.,
                    theme.ink,
                    FontWeight::MEDIUM,
                ))
                .into_any_element(),
        );
        update_rows.push(
            h_flex()
                .items_center()
                .gap(px(7.))
                .child(
                    Icon::new(if update.forced {
                        IconName::TriangleAlert
                    } else if newer {
                        IconName::Sparkles
                    } else if failed {
                        IconName::CircleAlert
                    } else {
                        IconName::CircleCheck
                    })
                    .size_4()
                    .text_color(if update.forced {
                        theme.danger
                    } else if newer {
                        theme.amber
                    } else if failed {
                        theme.danger
                    } else {
                        theme.green
                    }),
                )
                .child(txt(
                    if update.forced {
                        "发现新版本，远端标记为强制更新；本版本必须更新后才能继续使用。"
                    } else if newer {
                        "发现新版本，请在弹出的更新窗口中选择下载入口。"
                    } else if failed {
                        "更新检测失败。"
                    } else if self.remote.fetched {
                        "当前已是最新版本。"
                    } else {
                        "尚未获取远端版本信息。"
                    },
                    11.5,
                    if update.forced {
                        theme.danger
                    } else if newer {
                        theme.amber
                    } else if failed {
                        theme.danger
                    } else {
                        theme.green
                    },
                    FontWeight::MEDIUM,
                ))
                .into_any_element(),
        );
        if !self.remote_check_hint.is_empty() {
            update_rows.push(
                txt(
                    self.remote_check_hint.clone(),
                    11.,
                    theme.faint,
                    FontWeight::NORMAL,
                )
                .into_any_element(),
            );
        }
        update_rows.push(
            txt(
                "更新通道切换与镜像测速已移至设置。",
                11.,
                theme.faint,
                FontWeight::NORMAL,
            )
            .into_any_element(),
        );
        update_rows.push(
            Button::new("about-open-update-settings")
                .outline()
                .w_full()
                .icon(IconName::Settings)
                .label("转到设置修改")
                .on_click(cx.listener(|this, _, _, cx| this.open_update_settings(cx)))
                .into_any_element(),
        );
        let update_card = section_card(
            "版本信息",
            "查看当前版本、远端版本与更新检查结果；更新通道切换与镜像测速请在设置中修改。",
            theme,
            update_rows,
        );
        let license_rows = vec![
            info_row("BiliDownloader", "桌面程序", theme),
            info_row("下载内核", "BBDown 1.6.3（nilaoda/BBDown）", theme),
            info_row("媒体处理", "FFmpeg、aria2c、curl — 各自上游许可", theme),
            info_row("GPUI Kit", "Apache-2.0", theme),
            info_row("Rust / GPUI", "MIT / Apache-2.0", theme),
        ];
        let license_card = section_card("开放源代码许可", "", theme, license_rows);

        let about_body = v_flex()
            .id("about-scroll")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .gap(px(14.))
            .child(brand_card)
            .child(
                h_flex()
                    .gap(px(14.))
                    .items_start()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(14.))
                            .child(runtime_card)
                            .child(remote_card),
                    )
                    .child(
                        v_flex()
                            .w(px(430.))
                            .flex_shrink_0()
                            .gap(px(14.))
                            .child(update_card)
                            .child(license_card),
                    ),
            );
        v_flex()
            .flex_1()
            .min_h(px(0.))
            .gap(px(14.))
            .child(header)
            .child(about_body)
            .into_any_element()
    }
}

fn txt(text: impl Into<SharedString>, size: f32, color: Rgba, weight: FontWeight) -> Label {
    Label::new(text.into())
        .id(next_label_id())
        .text_size(px(size))
        .text_color(color)
        .font_weight(weight)
}

fn spinning_loader(color: Rgba, size: f32) -> AnyElement {
    Spinner::new()
        .icon(Icon::new(IconName::LoaderCircle))
        .color(color.into())
        .with_size(px(size))
        .into_any_element()
}

fn motion(duration_ms: u64) -> Animation {
    winui_animation(duration_ms, winui_ease_out)
}

fn dot(color: Rgba) -> AnyElement {
    div()
        .w(px(8.))
        .h(px(8.))
        .rounded_full()
        .bg(color)
        .flex_shrink_0()
        .into_any_element()
}

fn pill(text: &str, color: Rgba) -> AnyElement {
    div()
        .px(px(7.))
        .py(px(1.5))
        .rounded_full()
        .bg(color.opacity(0.14))
        .flex_shrink_0()
        .child(txt(
            util::trim_text(text, 28),
            10.,
            color,
            FontWeight::MEDIUM,
        ))
        .into_any_element()
}

fn page_header(title: &str, subtitle: &str, theme: Palette, right: AnyElement) -> AnyElement {
    h_flex()
        .flex_shrink_0()
        .items_end()
        .justify_between()
        .gap(px(16.))
        .child(
            v_flex()
                .flex_1()
                .min_w(px(0.))
                .gap(px(3.))
                .child(txt(title.to_string(), 24., theme.ink, FontWeight::BOLD))
                .child(txt(
                    subtitle.to_string(),
                    12.,
                    theme.muted,
                    FontWeight::NORMAL,
                )),
        )
        .child(right)
        .into_any_element()
}

fn option_row(title: &str, desc: &str, theme: Palette, control: AnyElement) -> AnyElement {
    h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(20.))
        .child(
            v_flex()
                .flex_1()
                .min_w(px(0.))
                .gap(px(3.))
                .child(txt(title.to_string(), 13., theme.ink, FontWeight::MEDIUM))
                .child(txt(desc.to_string(), 11., theme.faint, FontWeight::NORMAL)),
        )
        .child(control)
        .into_any_element()
}

fn section_card(title: &str, desc: &str, theme: Palette, rows: Vec<AnyElement>) -> AnyElement {
    let mut card = v_flex()
        .w_full()
        .flex_shrink_0()
        .gap(px(13.))
        .p(px(16.))
        .rounded(px(14.))
        .bg(theme.card)
        .border_1()
        .border_color(theme.stroke)
        .child(txt(title.to_string(), 14., theme.ink, FontWeight::SEMIBOLD));
    if !desc.trim().is_empty() {
        card = card.child(txt(desc.to_string(), 11., theme.faint, FontWeight::NORMAL));
    }
    card.children(rows).into_any_element()
}

fn info_card(title: &str, body: &str, theme: Palette) -> AnyElement {
    v_flex()
        .w_full()
        .gap(px(5.))
        .p(px(12.))
        .rounded(px(10.))
        .bg(theme.card_alt)
        .border_1()
        .border_color(theme.stroke)
        .child(
            h_flex()
                .items_center()
                .gap(px(6.))
                .child(Icon::new(IconName::Info).text_color(theme.accent).size_4())
                .child(txt(title.to_string(), 12., theme.muted, FontWeight::MEDIUM)),
        )
        .child(txt(body.to_string(), 11., theme.faint, FontWeight::NORMAL))
        .into_any_element()
}

fn info_row(label: &str, value: &str, theme: Palette) -> AnyElement {
    h_flex()
        .w_full()
        .items_start()
        .gap(px(12.))
        .child(div().w(px(128.)).flex_shrink_0().child(txt(
            label.to_string(),
            11.,
            theme.faint,
            FontWeight::NORMAL,
        )))
        .child(div().flex_1().min_w(px(0.)).child(txt(
            value.to_string(),
            11.5,
            theme.muted,
            FontWeight::MEDIUM,
        )))
        .into_any_element()
}

fn multiline_label(text: &str, size: f32, color: Rgba) -> AnyElement {
    let lines: Vec<AnyElement> = text
        .lines()
        .map(|line| {
            txt(
                if line.trim().is_empty() {
                    " ".to_string()
                } else {
                    line.to_string()
                },
                size,
                color,
                FontWeight::NORMAL,
            )
            .into_any_element()
        })
        .collect();
    v_flex()
        .w_full()
        .gap(px(3.))
        .children(lines)
        .into_any_element()
}

/// Argus `segment_face`：分段控件中不滑动的选中项使用抬起的 control_checked
/// 内面、1px 外环和浅色主题阴影。清晰度与分 P 选项因需要换行，采用这种
/// 逐项胶囊而不是跨行滑动的单胶囊。
fn segment_face(theme: Palette) -> Div {
    let mut face = div()
        .absolute()
        .inset_0()
        .rounded(px(4.))
        .border_1()
        .border_color(theme.stroke)
        .child(div().size_full().rounded(px(3.)).bg(theme.control_checked));
    if theme.control_checked.a >= 1.0 {
        face = face.shadow(vec![BoxShadow {
            color: rgba(0x00000014).into(),
            offset: point(px(0.), px(1.)),
            blur_radius: px(2.),
            spread_radius: px(0.),
            inset: false,
        }]);
    }
    face
}

fn choice_chip<F>(
    id: &str,
    label: &str,
    active: bool,
    disabled: bool,
    theme: Palette,
    cx: &mut Context<AppView>,
    on_click: F,
) -> AnyElement
where
    F: Fn(&mut AppView, &mut Context<AppView>) + 'static,
{
    let color = if active { theme.accent } else { theme.muted };
    let mut chip = div()
        .id(SharedString::from(id.to_string()))
        .relative()
        .h(px(26.))
        .px(px(10.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .rounded(px(4.))
        .opacity(if disabled { 0.5 } else { 1.0 });
    if !disabled {
        chip = chip.cursor_pointer();
        if !active {
            chip = chip
                .hover(move |style| style.bg(theme.hover))
                .active(move |style| style.bg(theme.press));
        }
    }
    if active {
        chip = chip.child(segment_face(theme));
    }
    chip.child(txt(label.to_string(), 12.5, color, FontWeight::MEDIUM))
        .on_click(cx.listener(move |this, _, _, cx| {
            if !disabled {
                on_click(this, cx);
            }
        }))
        .into_any_element()
}

impl<const N: usize> NavMotion<N> {
    fn transitioning(&self) -> bool {
        self.from != self.to
            && !WINUI_REDUCE_MOTION.load(Ordering::Relaxed)
            && self.started.elapsed() < Duration::from_millis(NAV_TRANSITION_MS)
    }

    fn item(
        &self,
        index: usize,
        label: &'static str,
        name: IconName,
        collapsed: bool,
        theme: Palette,
    ) -> Stateful<Div> {
        let prefix = self.prefix;
        let active = self.to == index;
        let color_active = (active || index == self.from) && self.transitioning();
        let to_text = if active { theme.ink } else { theme.muted };
        let from_text = if index == self.from {
            theme.ink
        } else {
            theme.muted
        };
        let to_icon = if active { theme.accent } else { theme.faint };
        let from_icon = if index == self.from {
            theme.accent
        } else {
            theme.faint
        };
        let icon_motion = self.icons[index].motion(name);
        let icon: AnyElement = if color_active || icon_motion.is_some() {
            let color_duration = if color_active { NAV_TRANSITION_MS } else { 0 };
            let motion_duration = icon_motion
                .map(|(motion, _, _)| motion.duration().as_millis() as u64)
                .unwrap_or(0);
            let duration = color_duration.max(motion_duration);
            let key = ElementId::NamedInteger(
                SharedString::from(format!("{prefix}-icon-{}-{}", label, self.serial)),
                self.icons[index].plays,
            );
            let nav_started = self.started;
            Icon::new(name)
                .size_4()
                .with_animation(
                    key,
                    winui_animation(duration, winui_ease_enter),
                    move |icon, _| {
                        let mut icon = if color_active {
                            let t = (nav_started.elapsed().as_secs_f32()
                                / Duration::from_millis(NAV_TRANSITION_MS).as_secs_f32())
                            .clamp(0.0, 1.0);
                            icon.text_color(mix_rgba(from_icon, to_icon, winui_ease_out(t)))
                        } else {
                            icon.text_color(to_icon)
                        };
                        if let Some((motion, since, _)) = icon_motion {
                            let t = motion.played(Some(since), Instant::now()).unwrap_or(1.0);
                            let pose = motion.pose(t);
                            if pose != IconPose::REST {
                                icon = icon.transform(pose.transformation());
                            }
                        }
                        icon
                    },
                )
                .into_any_element()
        } else {
            Icon::new(name)
                .size_4()
                .text_color(to_icon)
                .into_any_element()
        };
        let label: AnyElement = if color_active {
            Label::new(label)
                .id(next_label_id())
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .with_animation(
                    SharedString::from(format!("{prefix}-label-color-{}-{}", label, self.serial)),
                    winui_color_motion(),
                    move |this, delta| this.text_color(mix_rgba(from_text, to_text, delta)),
                )
                .into_any_element()
        } else {
            txt(label, 13., to_text, FontWeight::MEDIUM).into_any_element()
        };
        let mut item = h_flex()
            .id(SharedString::from(format!("{prefix}-{index}")))
            .w_full()
            .items_center()
            .gap(px(if collapsed { 0.0 } else { 10.0 }))
            .px(px(if collapsed { 0.0 } else { 14.0 }))
            .rounded(px(4.))
            .bg(theme.transparent)
            .cursor_pointer()
            .hover(move |style| {
                style.bg(if active {
                    theme.hover_strong
                } else {
                    theme.hover
                })
            })
            .active(move |style| style.bg(theme.press))
            .child(icon);
        if collapsed {
            item = item.justify_center();
        } else {
            item = item.child(label);
        }
        item
    }

    // 背景和左侧强调条共用动画；主菜单跨组时直接定位到新组中的目标行。
    fn selection(
        &self,
        group: std::ops::Range<usize>,
        height: f32,
        gap: f32,
        theme: Palette,
    ) -> Option<AnyElement> {
        if !group.contains(&self.to) {
            return None;
        }
        let to = (self.to - group.start) as f32;
        let from = if group.contains(&self.from) && self.transitioning() {
            (self.from - group.start) as f32
        } else {
            to
        };
        let step = height + gap;
        let mut face = div()
            .absolute()
            .left(px(0.))
            .right(px(0.))
            .top(px(0.))
            .h(px(height))
            .rounded(px(4.))
            .border_1()
            .border_color(theme.stroke)
            .bg(theme.control_checked);
        if theme.control_checked.a >= 1.0 {
            face = face.shadow(vec![BoxShadow {
                color: rgba(0x00000014).into(),
                offset: point(px(0.), px(1.)),
                blur_radius: px(2.),
                spread_radius: px(0.),
                inset: false,
            }]);
        }
        Some(
            face.with_animation(
                SharedString::from(format!(
                    "{}-selection-{}-{}",
                    self.prefix, group.start, self.serial
                )),
                winui_move_motion(),
                move |this, delta| {
                    let position = from + (to - from) * delta;
                    this.top(px(position * step))
                },
            )
            .child(
                div()
                    .absolute()
                    .left(px(1.))
                    .top(px((height - 16.0) / 2.0))
                    .w(px(3.))
                    .h(px(16.))
                    .rounded(px(2.))
                    .bg(theme.accent),
            )
            .into_any_element(),
        )
    }

    fn secondary_track(
        &self,
        title: &'static str,
        items: [Stateful<Div>; N],
        theme: Palette,
    ) -> AnyElement {
        let rows = v_flex()
            .relative()
            .w_full()
            .gap(px(SECONDARY_NAV_GAP))
            .children(self.selection(0..N, SECONDARY_ITEM_HEIGHT, SECONDARY_NAV_GAP, theme))
            .children(items.map(|item| item.h(px(SECONDARY_ITEM_HEIGHT))));
        let nav = div()
            .w_full()
            .p(px(SECONDARY_TRACK_PADDING))
            .rounded(px(6.))
            .border_1()
            .border_color(theme.stroke)
            .bg(theme.layer)
            .child(rows);
        v_flex()
            .w(px(SECONDARY_NAV_WIDTH))
            .flex_shrink_0()
            .h_full()
            .gap(px(8.))
            .pt(px(2.))
            .child(txt(title, 11., theme.faint, FontWeight::SEMIBOLD))
            .child(nav)
            .into_any_element()
    }
}

fn mini_theme_preview(dark: bool, accent: Rgba, compact: bool) -> AnyElement {
    let bg = if dark { rgb(0x17181C) } else { rgb(0xF3F3F3) };
    let side = if dark { rgb(0x222329) } else { rgb(0xE7E8EC) };
    let card = if dark { rgb(0x2C2E35) } else { rgb(0xFFFFFF) };
    let line = if dark {
        rgba(0xFFFFFF24)
    } else {
        rgba(0x00000024)
    };
    let strong = if dark {
        rgba(0xFFFFFF52)
    } else {
        rgba(0x00000048)
    };
    let side_width = if compact { 20.0 } else { 36.0 };
    let pad = if compact { 4.0 } else { 7.0 };
    let content_pad = if compact { 5.0 } else { 9.0 };
    let gap = if compact { 3.0 } else { 5.0 };
    let card_height = if compact { 18.0 } else { 25.0 };
    h_flex()
        .size_full()
        .bg(bg)
        .child(
            v_flex()
                .w(px(side_width))
                .h_full()
                .flex_shrink_0()
                .bg(side)
                .p(px(pad))
                .gap(px(3.))
                .child(
                    div()
                        .w(px(if compact { 10. } else { 18. }))
                        .h(px(3.))
                        .rounded(px(1.5))
                        .bg(accent),
                )
                .child(
                    div()
                        .w(px(if compact { 12. } else { 20. }))
                        .h(px(3.))
                        .rounded(px(1.5))
                        .bg(strong),
                )
                .child(
                    div()
                        .w(px(if compact { 9. } else { 16. }))
                        .h(px(3.))
                        .rounded(px(1.5))
                        .bg(line),
                )
                .child(
                    div()
                        .w(px(if compact { 11. } else { 18. }))
                        .h(px(3.))
                        .rounded(px(1.5))
                        .bg(line),
                ),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w(px(0.))
                .h_full()
                .p(px(content_pad))
                .gap(px(gap))
                .child(
                    div()
                        .w(px(if compact { 24. } else { 46. }))
                        .h(px(4.))
                        .rounded(px(2.))
                        .bg(strong),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(card_height))
                        .rounded(px(4.))
                        .bg(card)
                        .border_1()
                        .border_color(line)
                        .p(px(if compact { 4. } else { 6. }))
                        .child(
                            div()
                                .w(px(if compact { 22. } else { 38. }))
                                .h(px(3.))
                                .rounded(px(1.5))
                                .bg(line),
                        ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(4.))
                        .child(
                            div()
                                .w(px(if compact { 16. } else { 28. }))
                                .h(px(7.))
                                .rounded(px(3.5))
                                .bg(accent),
                        )
                        .child(
                            div()
                                .w(px(if compact { 18. } else { 30. }))
                                .h(px(3.))
                                .rounded(px(1.5))
                                .bg(line),
                        ),
                ),
        )
        .into_any_element()
}

fn winui_theme_card<F>(
    id: &str,
    label: &str,
    selected: bool,
    preview: AnyElement,
    theme: Palette,
    cx: &mut Context<AppView>,
    on_click: F,
) -> AnyElement
where
    F: Fn(&mut AppView, &mut Context<AppView>) + 'static,
{
    let bg = if selected {
        theme.selected
    } else {
        theme.transparent
    };
    div()
        .id(SharedString::from(id.to_string()))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .p(px(6.))
        .rounded(px(10.))
        .border_2()
        .border_color(if selected {
            theme.accent
        } else {
            theme.transparent
        })
        .bg(bg)
        .cursor_pointer()
        .hover(move |style| style.bg(if selected { bg } else { theme.hover }))
        .active(move |style| style.bg(theme.selected))
        .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx)))
        .child(
            div()
                .w(px(144.))
                .h(px(84.))
                .rounded(px(8.))
                .overflow_hidden()
                .border_1()
                .border_color(theme.stroke)
                .child(preview),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(5.))
                .child(txt(label.to_string(), 12., theme.ink, FontWeight::MEDIUM))
                .child(if selected {
                    Icon::new(IconName::Check)
                        .size_3()
                        .text_color(theme.accent)
                        .into_any_element()
                } else {
                    div().into_any_element()
                }),
        )
        .into_any_element()
}

fn winui_accent_swatch<F>(
    id: &str,
    label: &str,
    color: Rgba,
    selected: bool,
    theme: Palette,
    cx: &mut Context<AppView>,
    on_click: F,
) -> AnyElement
where
    F: Fn(&mut AppView, &mut Context<AppView>) + 'static,
{
    let _ = label;
    div()
        .id(SharedString::from(id.to_string()))
        .w(px(38.))
        .h(px(38.))
        .rounded_full()
        .border_2()
        .border_color(if selected {
            theme.ink
        } else {
            theme.transparent
        })
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |style| style.bg(theme.hover))
        .active(move |style| style.bg(theme.selected))
        .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx)))
        .child(
            div()
                .w(px(26.))
                .h(px(26.))
                .rounded_full()
                .bg(color)
                .border_1()
                .border_color(rgba(0xFFFFFF3A))
                .child(if selected {
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(IconName::Check)
                                .size_3()
                                .text_color(accent_on_color(color)),
                        )
                        .into_any_element()
                } else {
                    div().into_any_element()
                }),
        )
        .into_any_element()
}

/// 清晰度下拉的当前选项键；旧配置里保存的默认优先级列表也视为「自动」。
fn quality_priority_option(value: &str) -> &str {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed == DEFAULT_DFN_PRIORITY {
        "auto"
    } else {
        trimmed
    }
}

/// 单个下载页只接受一个目标；下载队列页继续使用批量解析。
fn single_target(raw: &str) -> String {
    normalize_targets(raw)
        .into_iter()
        .next()
        .unwrap_or_default()
}

fn enqueue_targets(
    queue: &mut Vec<QueueItem>,
    next_id: &mut u64,
    raw: &str,
    page: Result<String, String>,
    start_now: bool,
    configure: impl Fn(&mut QueueItem),
) -> Result<usize, String> {
    let targets = normalize_targets(raw);
    if targets.is_empty() {
        return Err("请先填写视频地址或视频号".into());
    }
    // 先验证全部输入，避免重新提交相同地址时因分 P 无效而丢失原任务。
    let page = page?;
    let mut count = 0;
    for url in targets {
        if !start_now && queue.iter().any(|item| item.url == url) {
            continue;
        }
        let mut item = QueueItem::new(*next_id, url);
        *next_id = next_id.wrapping_add(1);
        item.page = page.clone();
        item.open_folder = start_now;
        configure(&mut item);
        if start_now {
            queue.retain(|old| old.url != item.url);
            queue.insert(0, item);
            return Ok(1);
        }
        queue.push(item);
        count += 1;
    }
    if count == 0 {
        return Err("这些地址已在队列中".into());
    }
    Ok(count)
}

fn quality_priority_label(value: &str) -> String {
    match quality_priority_option(value) {
        "auto" => "自动（最高清晰度）".to_string(),
        other => other.to_string(),
    }
}

fn winui_select_trigger(
    id: &str,
    label: &str,
    open: bool,
    bounds_slot: Rc<RefCell<Option<Bounds<Pixels>>>>,
    theme: Palette,
    cx: &mut Context<AppView>,
    kind: SelectKind,
) -> AnyElement {
    let slot = bounds_slot.clone();
    div()
        .id(SharedString::from(id.to_string()))
        .relative()
        .w(px(214.))
        .h(px(32.))
        .flex()
        .items_center()
        .justify_between()
        .px(px(10.))
        .rounded(px(4.))
        .border_1()
        .border_color(if open { theme.accent } else { theme.stroke })
        .bg(theme.control_face)
        .cursor_pointer()
        .hover(move |style| style.bg(theme.control_hover))
        .active(move |style| style.bg(theme.press))
        .on_prepaint(move |bounds, _, _| {
            *slot.borrow_mut() = Some(bounds);
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            let opening = this.open_select != Some(kind);
            this.open_select = if opening { Some(kind) } else { None };
            if opening {
                this.select_popup_serial = this.select_popup_serial.wrapping_add(1);
            }
            cx.notify();
        }))
        .child(txt(label.to_string(), 12.5, theme.ink, FontWeight::NORMAL))
        .child(
            Icon::new(if open {
                IconName::ChevronUp
            } else {
                IconName::ChevronDown
            })
            .size_4()
            .text_color(theme.muted),
        )
        .child(
            div()
                .absolute()
                .left(px(0.))
                .right(px(0.))
                .bottom(px(0.))
                .h(px(1.))
                .bg(theme.control_edge),
        )
        .into_any_element()
}

fn progress_bar(progress: u8, color: Rgba, theme: Palette, height: f32) -> AnyElement {
    let ratio = (progress as f32 / 100.0).clamp(0.0, 1.0);
    div()
        .w_full()
        .h(px(height))
        .rounded_full()
        .bg(theme.input)
        .overflow_hidden()
        .child(div().h_full().w(relative(ratio)).rounded_full().bg(color))
        .into_any_element()
}

fn animated_progress_bar(
    id: SharedString,
    from: f32,
    to: f32,
    color: Rgba,
    theme: Palette,
    height: f32,
) -> AnyElement {
    let from = (from / 100.0).clamp(0.0, 1.0);
    let to = (to / 100.0).clamp(0.0, 1.0);
    div()
        .w_full()
        .h(px(height))
        .rounded_full()
        .bg(theme.input)
        .overflow_hidden()
        .child(div().h_full().rounded_full().bg(color).with_animation(
            id,
            motion(250),
            move |this, delta| this.w(relative(from + (to - from) * delta)),
        ))
        .into_any_element()
}

fn status_style(status: QueueStatus, theme: Palette) -> (Rgba, &'static str) {
    match status {
        QueueStatus::Pending => (theme.faint, "等待"),
        QueueStatus::Downloading => (theme.accent, "下载中"),
        QueueStatus::Success => (theme.green, "完成"),
        QueueStatus::Failed => (theme.danger, "失败"),
        QueueStatus::Stopped => (theme.amber, "已停止"),
    }
}

fn metric_card(
    theme: Palette,
    label: &'static str,
    value: String,
    unit: &'static str,
    sub: String,
    color: Rgba,
) -> AnyElement {
    let value_id = SharedString::from(format!("metric-{label}-{value}"));
    let value_element = div()
        .text_size(px(29.))
        .line_height(px(30.))
        .font_weight(FontWeight::BOLD)
        .text_color(theme.ink)
        .child(value)
        .with_animation(value_id, motion(167), |this, delta| {
            this.opacity(0.35 + 0.65 * delta)
                .mt(px((1.0 - delta) * 4.0))
        });
    div()
        .flex_1()
        .min_w(px(170.))
        .h(px(88.))
        .rounded(px(12.))
        .bg(theme.card)
        .border_1()
        .border_color(theme.stroke)
        .px(px(16.))
        .py(px(12.))
        .flex()
        .flex_col()
        .justify_between()
        .child(
            h_flex()
                .items_center()
                .gap(px(7.))
                .child(dot(color))
                .child(txt(label.to_string(), 12., theme.muted, FontWeight::MEDIUM)),
        )
        .child(
            h_flex().items_end().w_full().child(
                h_flex()
                    .items_center()
                    .gap(px(6.))
                    .child(value_element)
                    .child(
                        div()
                            .pb(px(3.))
                            .text_size(px(12.))
                            .text_color(theme.muted)
                            .child(unit),
                    ),
            ),
        )
        .child(txt(sub, 11., theme.faint, FontWeight::NORMAL))
        .into_any_element()
}

fn render_qr(url: &str, _theme: Palette) -> AnyElement {
    let Ok(code) = qrcodegen::QrCode::encode_text(url, qrcodegen::QrCodeEcc::Medium) else {
        return txt(
            "二维码内容过长，无法生成",
            11.,
            rgb(0x555555),
            FontWeight::NORMAL,
        )
        .into_any_element();
    };
    let quiet = 2;
    let total = code.size() + quiet * 2;
    let cell = (224.0 / total as f32).floor().max(2.0);
    let mut rows: Vec<AnyElement> = Vec::new();
    for y in 0..total {
        let mut modules: Vec<AnyElement> = Vec::new();
        for x in 0..total {
            let dark = x >= quiet
                && y >= quiet
                && x < total - quiet
                && y < total - quiet
                && code.get_module(x - quiet, y - quiet);
            modules.push(
                div()
                    .w(px(cell))
                    .h(px(cell))
                    .bg(if dark { rgb(0x0b0d10) } else { rgb(0xffffff) })
                    .into_any_element(),
            );
        }
        rows.push(
            h_flex()
                .h(px(cell))
                .gap(px(0.))
                .children(modules)
                .into_any_element(),
        );
    }
    div()
        .p(px(8.))
        .rounded(px(8.))
        .bg(rgb(0xffffff))
        .child(v_flex().gap(px(0.)).children(rows))
        .into_any_element()
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        reset_label_ids();
        WINUI_REDUCE_MOTION.store(cx.reduce_motion(), Ordering::Relaxed);
        if let Some(interval) = window.refresh_interval(cx) {
            let seconds = interval.as_secs_f32();
            if seconds.is_finite() && seconds > 0.0 {
                self.display_hz =
                    (1.0 / seconds).clamp(MOTION_FPS_MIN as f32, MOTION_FPS_MAX as f32);
            }
        }
        let configured_fps = configured_motion_fps(&self.config.fps_limit);
        let target_fps = effective_motion_fps(self.display_hz, &self.config.fps_limit);
        WINUI_MAX_FPS.store(target_fps, Ordering::Relaxed);
        let display_fps = if self.display_hz.is_finite() {
            self.display_hz
                .round()
                .clamp(MOTION_FPS_MIN as f32, MOTION_FPS_MAX as f32) as u32
        } else {
            60
        };
        // 自动模式与固定上限不低于显示器刷新率时都直接跟随 VSync；只有真正
        // 需要压低帧率时才启用定时器节流。
        WINUI_FRAME_CAP.store(
            configured_fps.is_some() && target_fps < display_fps,
            Ordering::Relaxed,
        );
        if cx.reduce_motion() {
            self.page_enter.settle();
            self.settings_enter.settle();
            self.download_enter.settle();
        }
        if cx.reduce_motion() {
            if let Some(reveal) = self.theme_reveal.take() {
                if !reveal.switched {
                    self.set_theme_dark(reveal.target_dark, cx);
                }
            }
        } else if let Some(reveal) = self.theme_reveal {
            let fade_done = reveal.switched
                && reveal
                    .fade_started
                    .map(|started| {
                        started.elapsed().as_secs_f32() >= THEME_REVEAL_FADE_MS as f32 / 1000.0
                    })
                    .unwrap_or(false);
            if fade_done {
                self.theme_reveal = None;
            } else {
                window.request_animation_frame();
            }
        }
        self.schedule_entrances(window, cx);
        let theme = Palette::for_mode(self.dark, accent_color(&self.config, self.dark));
        set_current_palette(theme);
        if !matches!(self.startup_state, StartupState::Ready) {
            let gate = self.render_startup_gate(theme, cx);
            let mut root = div().relative().size_full().child(gate);
            if let Some(overlay) = self.render_theme_reveal() {
                root = root.child(overlay);
            }
            return root.into_any_element();
        }
        let titlebar = self.render_titlebar(theme, cx);
        let sidebar = self.render_sidebar(theme, cx);
        let content = match self.page {
            Page::Home => self.render_home_page(theme, cx),
            Page::Download => self.render_download_page(theme, cx),
            Page::Login => self.render_login_page(theme, cx),
            Page::Settings => self.render_settings_page(theme, cx),
            Page::About => self.render_about_page(theme, cx),
        };
        let content = entrance_animated(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .child(content),
            "page-enter",
            &self.page_enter,
        );
        let statusbar = self.render_statusbar(theme);
        let popup = self.render_select_popup(theme, cx);
        let nav_tooltip = self.render_nav_tooltip(theme);
        let mut root = div()
            .flex()
            .flex_col()
            .size_full()
            .relative()
            .bg(theme.bg)
            .text_color(theme.ink)
            .font_family(".SystemUIFont")
            .child(titlebar)
            .child(
                h_flex()
                    .flex_1()
                    .min_h(px(0.))
                    .items_stretch()
                    .child(sidebar)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .min_h(px(0.))
                            .px(px(18.))
                            .pt(px(14.))
                            .pb(px(10.))
                            .child(content),
                    ),
            )
            .child(statusbar);
        if let Some(nav_tooltip) = nav_tooltip {
            root = root.child(nav_tooltip);
        }
        if self.open_select.is_some() {
            root = root.child(
                deferred(
                    div()
                        .id("winui-select-backdrop")
                        .absolute()
                        .top(px(0.))
                        .left(px(0.))
                        .size_full()
                        .occlude()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_select = None;
                            cx.notify();
                        })),
                )
                .into_any_element(),
            );
        }
        if let Some(popup) = popup {
            root = root.child(popup);
        }
        if let Some(dialog) = self.render_update_dialog(theme, cx) {
            root = root.child(dialog);
        }
        if let Some(message) = self.toast_message.clone() {
            let color = if self.toast_error {
                theme.danger
            } else {
                theme.green
            };
            let toast = h_flex()
                .absolute()
                .right(px(22.))
                .max_w(px(520.))
                .items_center()
                .gap(px(9.))
                .px(px(14.))
                .py(px(10.))
                .rounded(px(10.))
                .bg(theme.card)
                .border_1()
                .border_color(color)
                .shadow(vec![BoxShadow {
                    color: rgba(0x00000066).into(),
                    offset: point(px(0.), px(6.)),
                    blur_radius: px(20.),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .occlude()
                .child(
                    Icon::new(if self.toast_error {
                        IconName::CircleAlert
                    } else {
                        IconName::CircleCheck
                    })
                    .size_4()
                    .text_color(color),
                )
                .child(txt(message, 12., theme.ink, FontWeight::MEDIUM))
                .with_animation(
                    SharedString::from(format!("toast-enter-{}", self.toast_serial)),
                    winui_animation(200, winui_ease_out),
                    |this, delta| this.opacity(delta).bottom(px(50.0 + (1.0 - delta) * 8.0)),
                )
                .into_any_element();
            root = root.child(toast);
        }
        if let Some(overlay) = self.render_theme_reveal() {
            root = root.child(overlay);
        }
        root.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ACCENT_PRESETS, DownloadTab, IconMotion, IconPose, NAV_PAGES, Page, RequestSequence,
        UpdateDialogKind, UpdateStatus, accent_color, accent_hex, accent_on_color,
        closest_accent_preset, configured_motion_fps, effective_motion_fps, icon_there_and_back,
        quality_priority_label, quality_priority_option, queue_update_dialog,
        should_load_update_links, single_target, update_status, winui_ease, winui_ease_enter,
        winui_ease_move,
    };
    use crate::model::{Config, DEFAULT_DFN_PRIORITY, QueueItem, QueueStatus, RemoteInfo};
    use std::time::{Duration, Instant};

    #[test]
    fn quality_priority_dropdown_maps_auto_and_explicit_values() {
        assert_eq!(quality_priority_option(""), "auto");
        assert_eq!(quality_priority_option(DEFAULT_DFN_PRIORITY), "auto");
        assert_eq!(quality_priority_option("1080P 高码率"), "1080P 高码率");
        assert_eq!(quality_priority_label(""), "自动（最高清晰度）");
        assert_eq!(
            quality_priority_label(DEFAULT_DFN_PRIORITY),
            "自动（最高清晰度）"
        );
        assert_eq!(quality_priority_label("720P 高清"), "720P 高清");
        assert_eq!(quality_priority_label("自定义优先级"), "自定义优先级");
    }

    #[test]
    fn single_download_keeps_only_the_first_target() {
        assert_eq!(single_target(" BV1aa "), "BV1aa");
        assert_eq!(single_target("BV1aa，BV1bb BV1cc"), "BV1aa");
        assert_eq!(single_target("  "), "");
    }

    #[test]
    fn invalid_single_submission_preserves_existing_queue_and_id() {
        let mut existing = QueueItem::new(1, "BV1aa".into());
        existing.status = QueueStatus::Success;
        existing.output_file = "previous.mp4".into();
        let mut queue = vec![existing];
        let mut next_id = 2;
        let result = super::enqueue_targets(
            &mut queue,
            &mut next_id,
            "BV1aa",
            Err("分 P 为空".into()),
            true,
            |_| {},
        );
        assert!(result.is_err());
        assert_eq!(next_id, 2);
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0].output_file, "previous.mp4");
        assert_eq!(queue[0].status, QueueStatus::Success);
    }

    #[test]
    fn single_start_replaces_only_its_target_and_batch_add_skips_duplicates() {
        let mut queue = vec![QueueItem::new(1, "BV1aa".into())];
        queue[0].status = QueueStatus::Stopped;
        let mut next_id = 2;
        let count = super::enqueue_targets(
            &mut queue,
            &mut next_id,
            "BV1aa，BV1bb BV1cc BV1bb",
            Ok("ALL".into()),
            false,
            |_| {},
        )
        .unwrap();
        assert_eq!(count, 2);
        let count = super::enqueue_targets(
            &mut queue,
            &mut next_id,
            "BV1cc",
            Ok("1,3-5".into()),
            true,
            |item| item.audio_mp3 = true,
        )
        .unwrap();
        assert_eq!(count, 1);
        assert_eq!(queue.len(), 3);
        assert_eq!(queue[0].url, "BV1cc");
        assert_eq!(queue[0].page, "1,3-5");
        assert!(queue[0].audio_mp3 && queue[0].open_folder);
        assert_eq!(queue[1].status, QueueStatus::Stopped);
        assert_eq!(queue[2].url, "BV1bb");
        assert_eq!(queue[2].status, QueueStatus::Pending);
    }

    #[test]
    fn preset_accent_resolves_per_theme_mode() {
        let mut cfg = Config::default();
        cfg.theme_color = "green".into();
        cfg.accent_follow_system = false;
        assert_eq!(accent_hex(accent_color(&cfg, true)), "#00CC6A");
        assert_eq!(accent_hex(accent_color(&cfg, false)), "#0F7B0F");
        assert_eq!(closest_accent_preset(&cfg, true), Some("green"));
    }

    #[test]
    fn legacy_hex_theme_color_is_supported() {
        let mut cfg = Config::default();
        cfg.theme_color = "#7C3AED".into();
        cfg.accent_follow_system = false;
        assert_eq!(accent_hex(accent_color(&cfg, true)), "#7C3AED");
        assert_eq!(accent_hex(accent_color(&cfg, false)), "#7C3AED");
    }

    #[test]
    fn accent_contrast_picks_readable_foreground() {
        assert!(accent_on_color(gpui_kit::rgb(0x4CC2FF)).r < 0.2);
        assert!(accent_on_color(gpui_kit::rgb(0x005FB8)).r > 0.9);
    }

    #[test]
    fn winui_theme_presets_are_distinct() {
        let mut ids = std::collections::HashSet::new();
        for preset in ACCENT_PRESETS {
            assert!(ids.insert(preset.id));
            assert_ne!(preset.dark, preset.light);
        }
        assert_eq!(ids.len(), 12);
    }

    #[test]
    fn winui_easing_is_bounded_and_monotonic() {
        for curve in [winui_ease, winui_ease_enter, winui_ease_move] {
            assert!(curve(0.0).abs() < 0.001);
            assert!((curve(1.0) - 1.0).abs() < 0.001);
            let mut previous = 0.0;
            for step in 0..=100 {
                let value = curve(step as f32 / 100.0);
                assert!((0.0..=1.0).contains(&value));
                assert!(value + 0.0001 >= previous);
                previous = value;
            }
        }
    }

    #[test]
    fn top_level_navigation_matches_legacy_web_ui() {
        let labels: Vec<&str> = NAV_PAGES.iter().map(|page| page.label()).collect();
        assert_eq!(labels, vec!["首页", "下载", "登录", "设置", "关于"]);
        assert_eq!(Page::from_key("queue"), Some(Page::Download));
        assert_eq!(DownloadTab::Single.label(), "单个下载");
        assert_eq!(DownloadTab::Queue.label(), "下载队列");
        assert_eq!(DownloadTab::from_index(1), DownloadTab::Queue);
    }

    #[test]
    fn update_status_matches_legacy_rules() {
        fn remote(version: &str, flag: &str) -> RemoteInfo {
            RemoteInfo {
                prog_ver: version.into(),
                update: flag.into(),
                ..Default::default()
            }
        }

        let optional = update_status(&remote("2.2.2", "n"), "2.2.1");
        assert!(optional.available);
        assert!(!optional.forced);

        let forced = update_status(&remote("2.2.2", "y"), "2.2.1");
        assert!(forced.available);
        assert!(forced.forced);

        // update=y 本身不会触发强制更新，必须是远端版本也确实更新。
        let same_version = update_status(&remote("2.2.1", "y"), "2.2.1");
        assert!(!same_version.available);
        assert!(!same_version.forced);

        let older = update_status(&remote("2.2.0", "y"), "2.2.1");
        assert!(!older.available);
        assert!(!older.forced);

        let missing = update_status(&remote("", "y"), "2.2.1");
        assert!(!missing.available);
        assert!(!missing.forced);

        let normalized = update_status(&remote(" 2.2.2 ", " Y "), "2.2.1");
        assert!(normalized.available);
        assert!(normalized.forced);
    }

    #[test]
    fn update_channel_json_is_loaded_only_for_available_updates() {
        let mut remote = RemoteInfo {
            prog_ver: "2.2.1".into(),
            update: "y".into(),
            update_json_url: "https://example.com/update.json".into(),
            ..Default::default()
        };
        assert!(!should_load_update_links(&remote, "2.2.1"));
        assert!(!should_load_update_links(&remote, "2.2.2"));

        remote.prog_ver = "2.2.2".into();
        assert!(should_load_update_links(&remote, "2.2.1"));

        remote.prog_ver = "2.2.0".into();
        assert!(!should_load_update_links(&remote, "2.2.1"));

        remote.prog_ver = "2.2.2".into();
        remote.update_json_url.clear();
        assert!(!should_load_update_links(&remote, "2.2.1"));
    }

    #[test]
    fn update_dialog_follows_startup_once_and_manual_reopen_rules() {
        let optional = UpdateStatus {
            available: true,
            forced: false,
        };
        let forced = UpdateStatus {
            available: true,
            forced: true,
        };
        let no_update = UpdateStatus {
            available: false,
            forced: false,
        };
        let mut forced_shown = false;
        let mut optional_shown = false;

        assert_eq!(
            queue_update_dialog(optional, false, &mut forced_shown, &mut optional_shown),
            Some(UpdateDialogKind::Optional)
        );
        assert_eq!(
            queue_update_dialog(optional, false, &mut forced_shown, &mut optional_shown),
            None
        );
        assert_eq!(
            queue_update_dialog(optional, true, &mut forced_shown, &mut optional_shown),
            Some(UpdateDialogKind::Optional)
        );

        // 同一会话中从可选升级为强制更新时，仍必须弹出不可关闭的阻断弹窗。
        assert_eq!(
            queue_update_dialog(forced, false, &mut forced_shown, &mut optional_shown),
            Some(UpdateDialogKind::Forced)
        );
        assert_eq!(
            queue_update_dialog(forced, false, &mut forced_shown, &mut optional_shown),
            None
        );
        assert_eq!(
            queue_update_dialog(forced, true, &mut forced_shown, &mut optional_shown),
            Some(UpdateDialogKind::Forced)
        );
        assert_eq!(
            queue_update_dialog(no_update, true, &mut forced_shown, &mut optional_shown),
            None
        );
    }

    #[test]
    fn only_latest_update_request_or_mirror_test_can_publish_result() {
        let mut requests = RequestSequence::default();
        let first = requests.begin();
        let second = requests.begin();
        assert!(!requests.is_current(first));
        assert!(requests.is_current(second));
        requests.cancel();
        assert!(!requests.is_current(second));
        let after_cancel = requests.begin();
        assert!(requests.is_current(after_cancel));

        // 不同类别的在途请求各自编号，互不误伤。
        let mut mirror_tests = RequestSequence::default();
        let old_mirror = mirror_tests.begin();
        let new_mirror = mirror_tests.begin();
        assert!(!mirror_tests.is_current(old_mirror));
        assert!(mirror_tests.is_current(new_mirror));
        assert!(requests.is_current(after_cancel));
    }

    #[test]
    fn motion_frame_rate_follows_display_unless_fixed() {
        assert_eq!(effective_motion_fps(59.94, ""), 60);
        assert_eq!(effective_motion_fps(179.99998, ""), 180);
        assert_eq!(effective_motion_fps(144.0, "invalid"), 144);
        assert_eq!(effective_motion_fps(144.0, "0"), 144);
        assert_eq!(effective_motion_fps(59.94, "120"), 120);
        assert_eq!(effective_motion_fps(180.0, "60"), 60);
        assert_eq!(effective_motion_fps(60.0, "999"), 360);
        assert_eq!(effective_motion_fps(60.0, "1"), 24);
        assert_eq!(configured_motion_fps(" 120 "), Some(120));
        assert_eq!(configured_motion_fps(""), None);
        assert_eq!(configured_motion_fps("0"), None);
    }

    #[test]
    fn icon_motion_tracks_argus_poses_and_returns_to_rest() {
        let since = Instant::now();
        let at = |ms: u64| since + Duration::from_millis(ms);
        for (motion, total_ms) in [
            (IconMotion::Spin(-60.0), 420u64),
            (IconMotion::Swing(-40.0), 460),
            (IconMotion::Nudge(0.0, 2.0), 420),
            (IconMotion::Pop, 320),
        ] {
            assert_eq!(motion.played(None, at(0)), None);
            assert_eq!(motion.pose(1.0), IconPose::REST);
            assert_eq!(motion.played(Some(since), at(total_ms)), None);
        }
        let spin = IconMotion::Spin(-60.0);
        let t = spin.played(Some(since), at(210)).unwrap();
        assert!((t - 0.5).abs() < 0.001);
        let expected = (-60.0f32).to_radians() * (1.0 - winui_ease_move(t));
        assert!((spin.pose(t).turn - expected).abs() < 0.001);

        let nudge = IconMotion::Nudge(0.0, 2.0);
        let pose = nudge.pose(0.5);
        assert!(pose.shift.0.abs() < 0.001);
        assert!((pose.shift.1 - 2.0 * icon_there_and_back(0.5)).abs() < 0.001);

        let pop = IconMotion::Pop;
        assert_eq!(pop.pose(0.0), IconPose::REST);
        let pose = pop.pose(0.25);
        assert!((pose.scale.0 - pose.scale.1).abs() < 0.001);
        assert!(pose.scale.0 > 1.0);
    }
}
