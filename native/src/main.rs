#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod bbdown;
mod bili;
mod model;
mod portable;
mod util;

use gpui_kit::component::{Theme, ThemeMode, TitleBar};
use gpui_kit::*;

use app::AppView;

const APP_TITLE: &str = "BiliDownloader";

fn main() {
    if let Err(error) = portable::prepare_data() {
        portable::show_fatal(&error);
        return;
    }
    application()
        // `Assets` 只包含 gpui-component 的默认图标子集；原生版需要完整图标目录。
        .with_assets(assets::AllAssets)
        .run(|cx| {
            init(cx);
            let dark = app::initial_dark();
            Theme::change(
                if dark {
                    ThemeMode::Dark
                } else {
                    ThemeMode::Light
                },
                None,
                cx,
            );
            let mut titlebar = TitleBar::title_bar_options();
            titlebar.title = Some(APP_TITLE.into());
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    point(px(70.), px(45.)),
                    size(px(1420.), px(900.)),
                ))),
                window_min_size: Some(size(px(1180.), px(760.))),
                titlebar: Some(titlebar),
                app_owns_titlebar_drag: true,
                // 高刷动效不因窗口失焦退回 30fps；实际帧仍由 VSync 限制。
                inactive_frame_interval: None,
                ..Default::default()
            };
            open_window(options, cx, |window, cx| {
                cx.new(|cx| AppView::new(window, cx))
            })
            .detach_and_log_err(cx);
        });
}
