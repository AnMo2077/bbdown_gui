# BiliDownloader · 项目适配

[规范索引](AGENTS.md) · 当前开发版 2.4.5，Windows、Rust + GPUI Kit。这里记录已实现的项目特例，不随通用规范迁移到别的产品。

## 布局与入口

使用多页布局，默认 1420 × 900，最小 1180 × 760。标题栏左侧为 `Download` 品牌图标与 BiliDownloader，右侧为深浅主题切换。侧栏展开显示「工作区」、队列数和底部状态卡，折叠后保留紧凑状态。底栏左侧版本，右侧任务、BBDown 和 ffmpeg 状态。

| 组 | 按显示顺序排列的菜单与 `IconName` |
| --- | --- |
| 主菜单上组 | 首页 `House`、下载 `Download`、登录 `UserRound` |
| 主菜单下组 | 设置 `Settings`、关于 `Info` |
| 下载方式 | 单个下载 `FileDown`、下载队列 `ListVideo` |
| 设置分类 | 路径与工具 `FolderOpen`、下载与处理 `HardDriveDownload`、网络与接口 `Globe`、凭证与外观 `Palette` |

切换走 `navigate_to`、`set_download_tab`、`set_settings_section`。主菜单 `NAV_PAGES` 的分组边界是索引 3，二级项的 `ALL`、`index()`、文案、图标与内容分支要一致。验证「关于 → 转到设置修改」同时选中「设置」和「网络与接口」。

## 页面组成与滚动边界

| 页面 | 内容安排 | 滚动与操作 |
| --- | --- | --- |
| 首页 | 两个等宽列，间隔 14。左列公告、快捷操作；右列版本检查、核心文件状态 | `home-scroll` 只滚动正文；页头可检查更新 |
| 下载 → 单个下载 | 上方四张指标卡；下方左列新建下载、最近记录，右列当前任务宽 392，列间隔 14 | `download-left-scroll` 与任务日志独立；右侧空闲态保留打开下载目录入口 |
| 下载 → 下载队列 | 复用指标卡；下方依次为任务列表标题和操作、批量输入、列头、任务行 | `queue-list-scroll` 滚动任务行；空队列仍可批量添加 |
| 登录 | 左侧账号信息自适应，右侧扫码卡宽 410，间隔 14；二维码容器 240 × 240 | 详细返回内容在 `login-json-scroll` 中滚动。状态和刷新按钮始终与二维码同组 |
| 设置 | 路径与工具、下载与处理、网络与接口、凭证与外观。更新通道放在网络与接口首张卡 | `settings-scroll` 仅滚动分类正文；「保存设置」留在页头 |
| 关于 | 品牌卡通栏。下方左列运行环境、远程公告；右列宽 430，放版本信息、开放源代码许可 | `about-scroll` 滚动正文；「转到设置修改」直接选中网络与接口，避免重复放置测速与通道控件 |

主列使用 `flex_1()` 和 `min_w(0)`，有滚动子区的纵向父容器设 `min_h(0)`。固定宽度面板和按钮禁止被压扁。分 P、清晰度、色板和多渠道按钮允许换行，长日志不要反过来撑宽窗口。

## 控件特例

- 默认 `appearance_mode=System`、`theme_color=blue`、`accent_follow_system=false`、`sidebar_collapsed=false`、`fps_limit` 为空。主题、强调色、侧栏折叠、帧率、日志模式、默认清晰度和更新通道即时保存。路径和凭证等输入由「保存设置」提交；普通设置开关先更新内存配置。Cookie 和 Token 在 `InputState` 创建时设 `masked(true)`。
- 批量输入自动增高 2–4 行；指定分 P 输入宽 230。分 P 与单任务画质可换行，选择 MP3 或任务忙碌时禁用画质。全局画质用下拉，与单任务「跟随全局」区分。
- 指标卡为队列任务、当前进度、已完成、失败 / 已停止。队列中等待、下载中、完成、失败、已停止分别用 `faint`、`accent`、`green`、`danger`、`amber`。进度条：侧栏 4、队列行 5、当前任务 7；停止中当前任务转琥珀色。日志最新在前，最多 10 条，单条先裁至 80 字符再单行省略；面板高 120–220，局部滚动。
- `render_qr` 使用固定白底、`#0B0D10` 模块和整数网格，不随深浅主题反色。
- 启动时只绘制标题栏和居中启动卡，准备组件、检测更新、镜像待确认和失败状态各自显示反馈。首次测速或原镜像失效时等待确认。更新弹窗区分可选和强制：可选支持关闭、稍后及点击遮罩；强制仅退出或前往更新，不允许背景或 Esc 绕过。

## 预览与验收

开发预览可用 `--page settings --settings-section network`、`--page download --download-tab queue` 定位；`--subnav-tour` 轮换二级项，`--motion-tour` 轮换主页面，`--frame-benchmark 5` 辅助检查帧调度。`--mock-update latest|failed|optional|forced` 四选一模拟公告；可选和强制场景仍可能联网获取渠道。`BILIDOWNLOADER_HOME` 只改变数据目录，不隔离注册表，测试配置需单独隔离。

## 对照源码

- `Palette::for_mode`、`accent_color`、`accent_on_color`、`apply_component_theme` 和 `ui_palette()` 对应主题解析与同步。自绘 `Button` 的主按钮按下是 90% 不透明度；组件库的 `primary_active` 则是深色混白 24%、浅色混黑 18%。
- `Button`、`Switch`、`choice_chip`、`winui_select_trigger`、`render_select_popup`、`winui_theme_card`、`winui_accent_swatch` 对应控件。`render_download_queue_content` 的列宽依次为 28、自适应、162、130、104。表头与行共用水平内边距 14、列距 12。
- `NavMotion`、`EntranceClock`、`schedule_entrances`、`IconMotion`、`render_theme_reveal` 是动效入口。导航连点从上一个目标行起算。自绘动画走 `winui_animation`；开关调用独立的 `transition`，加载器用 `Spinner`，主题扩散按帧请求绘制，不能假设它们都受同一个限帧或减动开关控制。
- [控件规范](COMPONENTS.md) 中的键盘、焦点恢复、超长菜单滚动等为移植验收要求，不能据此推定当前自绘控件已完整支持。复选框与按筛选显示空态见 [Kugo 适配示例](PROJECT.kugo.md)。
- [main.rs](../native/src/main.rs)：窗口和图标资源。[app.rs](../native/src/app.rs)：布局、配色、控件、状态和动效。按上述符号名搜索。
- [model.rs](../native/src/model.rs)：配置默认值。[util.rs](../native/src/util.rs)：系统深浅模式和强调色。
- 当前开发版的主、二级导航共享实现，旧版截图中可能仍有侧栏主题按钮或关于页测速。变更设计时同步更新对应章节，保留根 README 的简洁结构。
