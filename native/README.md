# BiliDownloader 原生版

用 **Rust + GPUI Kit** 重写的 BiliDownloader 原生 Windows 桌面程序。它不再启动本地 HTTP 服务或依赖 Python / Edge WebView2，下载、队列、扫码登录、设置和公告更新都由 Rust 直接处理。

界面参考 [Ray-lea/Argus](https://github.com/Ray-lea/Argus)：暗色底、青蓝强调色、左侧导航、纯数字指标卡，以及低干扰的分组卡片。

## 功能

- **原生桌面窗口**：GPUI Kit 1.2 / GPUI，D3D11 渲染，自定义标题栏与可折叠的左侧导航栏；顶层菜单按旧版 Web UI 恢复为「首页 / 下载 / 登录 / 设置 / 关于」，指标卡不使用柱状“心率图”。
- **侧栏折叠**：左侧导航可一键折叠为 64px 单图标栏，展开态保留「工作区」、队列计数与底部状态卡片；折叠态只显示居中图标、紧凑状态点与主题图标按钮，悬停导航图标时在其右侧显示名称提示。宽度切换以 Argus 的 167ms `ease_move` 动画过渡，折叠状态写入配置并跨启动保持。
- **单文件便携版**：`portable` 特性会把 BBDown、ffmpeg 及 DLL、aria2c、curl 追加到 exe 末尾的 overlay，不进入 Windows 启动时加载的镜像段；首次启动先显示准备界面并后台解压到 `%TEMP%\AnMokkk_Studio\BiliDownloader\portable\<版本>`，之后启动直接复用，只需映射小型主程序。所有设置保存到注册表 `HKCU\Software\AnMokkk_Studio\BiliDownloader`，默认下载到系统视频目录的 `BiliDownloaders`。
- **WinUI 风格动效**：复用 Argus 的 Fluent 曲线与时长：控件过渡 167ms、导航/分段指示器 250ms `cubic-bezier(0.33, 0, 0.1, 1)`、页面/二级内容 250ms `cubic-bezier(0.33, 1, 0.68, 1)` 上滑进入，文字颜色 250ms 交叉淡变，下拉菜单 167ms 展开，Toast 与更新弹窗淡入上滑；侧栏图标悬停时播放 Argus 式一次性动作（旋转、摆动、轻推、缩放）；同时遵循系统「减少动画」设置。按钮、开关、分P/清晰度选择直接复用 Argus 的 `button_face` / `switch` / `segments` 设计：按钮即时 hover/active 与底部控制边；开关 40×20、167ms 拇指位移、hover/active 放大；分P/清晰度使用 `layer` 轨道与 `control_checked` 抬升胶囊；颜色全部从 App 的 `Palette` 读取，切换强调色或明暗主题立即联动。
- **动效帧率**：不再固定为 180 fps。界面读取 `Window::refresh_interval`，自动采用窗口所在显示器的刷新率（限制在 24–360 fps），并通过 `Window::observe_window_display` 在更换显示器或刷新率变化后立即更新；设置页可在「界面与动效」中查看当前刷新率，或选择自动 / 30 / 60 / 75 / 90 / 100 / 120 / 144 / 165 / 180 / 240 / 360 fps 的固定上限，选择后立即生效并保存。自动模式与固定上限不低于显示器刷新率时不设置 `with_max_fps`，直接跟随 VSync 的下一帧回调，避免定时唤醒与 VSync 错拍造成抽帧；只有固定上限低于显示器刷新率时才用 `with_max_fps` 定时器节流。所有过渡与图标动画共享这套调度；同时保留 `inactive_frame_interval = None`，窗口失焦不额外降频。
- **WinUI 风格主题设置**：浅色 / 深色 / 跟随系统主题预览卡片、12 个预设强调色（每种都有独立的明暗变体）、旧版 `#RRGGBB` 自定义强调色，以及读取 `HKCU\Software\Microsoft\Windows\DWM\AccentColor` 的「跟随 Windows」模式。
- **强调色全局生效**：导航选中条、按钮、开关、输入光标 / 选区 / 焦点环、进度条与指标卡都会跟随主题色；主按钮前景色按相对亮度自动选择深色或白色文字。
- **WinUI 风格 ComboBox**：强调色来源、登录日志密度、默认清晰度与更新通道使用自绘 GPUI 下拉控件：4px 圆角触发器、6px 圆角浮层、选中项左侧强调条与点击外部关闭。清晰度下拉提供「自动（最高清晰度）」以及 8K 到 360P 的各档位；自动保存为空值，下载时按从高到低的优先级选择当前账号可用的最高清晰度。
- **清晰度与登录状态**：每次下载前检查登录状态，并把应用验证过的 Cookie（`BBDown.data` 或设置 Cookie）通过 `--cookie` 显式传给 BBDown，避免 BBDown 不读取数据目录凭证而被当作游客；已登录用户可选择 4K / 1080P 及以上。未登录时 Web 接口通常只有 480P，应用会自动改用 TV 接口获得 720P，并在下载页提示登录后可选 1080P 及以上。已登录用户保持 Web 接口，不覆盖用户显式选择的 App / 国际版接口。
- **稳定下载器**：默认关闭 aria2c，使用 BBDown 内置下载器，避免部分镜像对 aria2c 返回 403 / 连接失败；下载流遇到 CDN 403 或网络中断时，应用会自动重新解析并最多重试 3 轮；仍可在设置中手动启用 aria2c。
- **下载与队列**：「下载」页内通过二级菜单切换「单个下载 / 下载队列」，不再把队列拆成顶层菜单；单个下载页只接受一条链接，队列页支持批量粘贴 BV / av / ep / ss 号与 b23.tv 短链，以及批量入队、调整顺序、移除、继续下载。
- **真实进度与日志**：读取 BBDown 的 stdout/stderr，解析百分比与进度条，显示当前进度、最新日志和错误摘要。最新日志固定单行高度、超长内容以省略号结束，面板内滚动而不会压缩裁切文字。
- **全部分 P 修复保留**：每条任务都显式传入 `-p ALL`，避免 `ss` / 番剧只下载第 1 集。
- **MP3 模式**：音频下载完成后调用 ffmpeg 转为 MP3，成功后再清理原始音频；转码失败时任务标记为失败并保留原始音频。停止下载也会中止正在运行的 ffmpeg。
- **跨盘归集**：每个任务先在独立暂存目录完成下载，再归集本次产生的媒体、弹幕、封面、字幕等产物；跨盘符时回退为复制校验后删除。归集失败会标记任务失败并保留尚未归集的文件，仅确认写入成功后才清理暂存目录。
- **扫码登录**：直接调用 B 站 passport 接口获取二维码，用 Rust 生成矢量二维码矩阵，轮询扫码状态并写入 `BBDown.data`。
- **登录检测**：只调用 `x/web-interface/nav`，输出关键字段和判断结果；详细 JSON 可在登录页展开。
- **昵称与会员**：显示昵称、UID、等级、凭证来源和会员标签；会员状态仅来自 nav 的 VIP 字段，**不根据清晰度推断**。
- **设置**：读写 `HKCU\Software\AnMokkk_Studio\BiliDownloader`，首次启动可从旧 `gui_config.json` 迁移；路径选择、下载引擎、清晰度下拉（自动 / 指定档位）、编码、接口、Cookie / Token、主题卡片、强调色、动效帧率上限、日志密度均可配置。
- **最近记录**：单个下载页保留最近下载记录，支持一键清除并同步写入数据目录的历史文件。
- **深色 / 浅色 / 跟随系统**：侧栏底部按钮可一键切换并保存。
- **关于与更新**：支持项目、GitHub 仓库、公告 / 日志，以及与旧版一致的版本判断、可选更新弹窗和强制更新阻断逻辑。关于页更新通道为下拉菜单（GitHub Raw（备用）、GitHub 国内镜像（默认）），默认使用国内镜像；国内镜像内置 gh-proxy.com、ghproxy.net、gh.ddlc.top、ghfile.geekertao.top、jsDelivr、ghfast.top 等备选，首次启动会并行测速并停留在结果界面，高亮最快镜像，用户确认或改选后才保存并继续；关于页展示每次测速结果并允许手动切换。JSON 下载渠道只在更新弹窗出现时展示。
- **本地数据**：无遥测、无账号上传；日志中的 Cookie / Token 会掩码；只保存配置、历史与队列。

## 更新检测与强制更新

- 读取远端公告接口中的 `prog_ver`、`log`、`update`、`url` 与 `updatejsonurl`。版本比较沿用旧版 `_version_tuple` 语义：先把 `-` 转成 `.`，再取每个点分段中的全部数字后逐段比较。
- 每次启动都必须重新联网请求远端公告，不读取任何本地更新缓存；公告与 JSON 请求都发送 `Cache-Control: no-store, no-cache, must-revalidate, max-age=0`、`Pragma: no-cache` 与 `Expires: 0`。
- 启动门禁的加载圆圈、首页 / 关于页「检查更新」按钮在检测中均使用循环旋转的 `Spinner`；检测结束后恢复静态 `RefreshCw` 图标，不会留下持续重绘。
- 检查完成前只显示启动门禁，不渲染主界面；检查成功后才进入首页，并启动登录检测、`--qr` 扫码登录或 `--start` 队列。主公告接口无法访问时停留在「无法检测更新」门禁；失败页不会自动切换通道，但提供手动「重试」「改用另一个通道重试」和「退出」，必须检测成功才会进入主界面。
- 关于页「当前通道」使用与设置页相同的 WinUI 下拉控件：默认选择「GitHub 国内镜像（默认）」，备选「GitHub Raw（备用）」。选择写入注册表配置的 `update_channel`（`github-raw` / `github-mirror`）；国内镜像具体使用 `update_mirror` 记录的镜像 id，未测速时为空，首次启动自动测速后写回。
- 更新请求只使用当前选中的通道，不会自动回退到另一个通道。GitHub Raw 直接请求 Raw 清单；GitHub 国内镜像使用 `update_mirror` 所选镜像代理 Raw 清单，并把 `updatejsonurl` 的 `raw.githubusercontent.com` 地址同样改写为所选镜像。若镜像未发布或代理不可用导致 403 / 404，检测结果记为失败，清空旧公告、版本信息、日志与更新渠道并显示错误。启动门禁同样严格使用当前选中通道。
- 首次启动测速完成后不会自动进入主页：启动门禁停留在「请确认国内镜像」界面，列出全部镜像的延迟与失败状态，高亮最快镜像；点击其他镜像可改选，点击「使用 … 并继续」后才保存到注册表并开始更新检测。若此时直接关闭程序，则镜像选择不保存，下次启动重新测速。
- 只有 `prog_ver` 非空且确实高于当前版本时才是可用更新；`update` 去除空白并忽略大小写后等于 `y` 时，才把该可用更新判定为强制更新。
- 版本相同、更旧或为空时，即使 `update=y` 也不更新、不强制。版本更新但 `update != y` 时为可选更新。
- `updatejsonurl` 指向的 JSON 渠道只在确实检测到新版本时才读取；关于页不展示这些下载渠道，只显示更新通道下拉菜单。可选 / 强制更新弹窗才显示 JSON 渠道，读取失败时回退默认地址。
- 启动后的首次自动检查：强制更新弹出不可关闭的「需要更新」弹窗，只有「退出」或更新入口；可选更新弹出「发现新版本」，可稍后、关闭或前往下载。
- 强制弹窗没有关闭按钮，点击遮罩背景与按 Esc 均不会关闭；背景交互被阻断。更新地址优先使用 `updatejsonurl` 指向的 JSON 文件，按 `urlNname` 显示每个渠道（当前为 GitHub Releases 与移动云盘）并打开对应 `urlN`；缺失或获取失败时回退到公告中的 `url`；两者都缺失时提示「更新地址缺失，请联系作者」。
- 手动「检查更新」不受“已展示”状态限制：可选或强制弹窗都会重新弹出；已是最新时只提示「已是最新版本」；成功启动后的手动检查失败只提示，不会退出。启动阶段的检查失败则阻断启动。
- 开发参数 `--mock-update optional|forced|latest|failed` 可在不发主公告请求的情况下验证以上流程；其中 `optional` / `forced` 仍会请求真实更新渠道 JSON，用于检查弹窗是否显示 `GitHub Releases(推荐)` 与 `移动云盘(国内用户)`。

更新清单入口（国内镜像包含多个备选）：

- GitHub Raw：`https://raw.githubusercontent.com/AnMo2077/bbdown_gui/main/bilidown.txt`
- GitHub 国内镜像候选：`gh-proxy.com`、`ghproxy.net`、`gh.ddlc.top`、`ghfile.geekertao.top`、`cdn.jsdelivr.net`、`ghfast.top`
- Raw 镜像文件位于仓库根目录的 `bilidown.txt` 与 `update-links.json`；其中 Raw 清单的 `updatejsonurl` 指向 Raw 版渠道 JSON。两个文件需要提交并推送到 `main` 分支后，备用地址才会生效。

启动检查失败时的门禁界面：

![启动更新检查失败](../docs/screenshots/native/startup-failed.png)

GitHub Raw 不可用时的严格失败状态（不显示旧日志）：

![GitHub Raw 检测失败](../docs/screenshots/native/about-update-failed.png)

关于页更新通道（仅保留 GitHub Raw 与 GitHub 国内镜像）：

![关于页更新通道与动效控件](../docs/screenshots/native/about-motion.png)

GitHub Raw 通过系统代理正常获取公告（2.4.3）：

![GitHub Raw 系统代理](../docs/screenshots/native/github-raw-proxy.png)

首次启动测速完成后停留确认镜像：

![确认国内镜像](../docs/screenshots/native/startup-mirror-confirm.png)

关于页展示测速结果并可手动切换镜像：

![关于页测速结果](../docs/screenshots/native/about-mirror-speedtest.png)

模拟数据下的两个更新弹窗：

| 可选更新 | 强制更新 |
| --- | --- |
| ![可选更新弹窗](../docs/screenshots/native/update-optional.png) | ![强制更新弹窗](../docs/screenshots/native/update-forced.png) |

## 界面

原生版截图位于仓库 [docs/screenshots/native](../docs/screenshots/native)：

- 首页：公告 + 版本检查 + 快捷操作 + 核心文件状态，与旧版首页信息一致
- 下载：二级菜单「单个下载 / 下载队列」；单个下载包含选项表单、当前任务与最近记录，队列包含批量添加、任务列表与状态
- 设置：二级菜单分类 + 右侧卡片设置；分类切换使用与主导航一致的选中胶囊动画
- 关于：支持项目、运行环境、公告与更新通道下拉菜单；各卡片不显示说明文字
- 首页：公告、版本检查、快捷操作、核心文件状态，只保留标题与功能内容，不显示说明文字
- 浅色主题：与暗色主题共用同一套指标卡、侧栏与表格布局
- 外观与强调色：WinUI 风格主题卡片、12 色色板、自定义主题色和系统强调色

实机截图中，登录页已与现有配置的 Cookie 成功联动并显示昵称 / UID / 大会员标签；扫码接口已成功生成二维码。

### 主题与强调色

- 外观设置位于「设置 → 凭证与外观」。三种主题卡片都绘制独立的微缩预览：左侧导航、内容卡片、强调色按钮与开关。
- 色板包含青蓝、Windows 蓝、靛蓝、紫罗兰、品红、玫红、赤红、橙色、琥珀、绿色、青绿、灰蓝；选中色以描边圈和对比色对勾标识。
- `theme_color` 继续兼容旧版的 `blue` / `purple` / `green` / `orange`，也支持 `#RGB` / `#RRGGBB` 自定义色值；`accent_follow_system = true` 时优先读取 Windows 系统强调色。
- 主题与强调色在点击后立即应用并保存；其它字段仍通过「保存设置」提交。
- 系统强调色读取当前机器的 `#00CC6A` 绿色，与色板中的「绿色」预设对应；选择「跟随 Windows」后仍可一键切回手动选择。

### 动效

- 左侧导航模仿 WinUI NavigationView：选中胶囊与左侧 3×16px 强调条作为同一层在上一项与当前项之间滑动，曲线、时长与 Argus 导航指示器一致（250ms，`cubic-bezier(0.33, 0, 0.1, 1)`），不再让背景瞬移；胶囊使用 Argus 的 `control_checked` 填充、1px 描边与浅色阴影，导航项圆角与 Fluent 控件统一为 4px。
- 下载页「单个下载 / 下载队列」和设置页分类共用同一个 `secondary_nav_item` / `secondary_selection` 组件：外层是与 Argus 分段控件一致的 `layer` 轨道（1px 描边、6px 圆角、2px 内边距），选中胶囊使用 `control_checked` 填充、5px 外环 + 4px 内面与浅色阴影，250ms 滑动；文字颜色 250ms 交叉淡变，二级内容 250ms 上滑进入。旧版「下载与队列拆成两个顶层菜单」的结构已移除。
- 导航文字与图标在 250ms 内交叉淡变：进入项从次级文字 / 弱化图标过渡到主文字 / 强调色，离开项反向过渡；所有标签使用固定字重，避免选中时文字宽度跳动。
- 页面切换复用 Argus 的页面进入动画：内容 250ms 按 `cubic-bezier(0.33, 1, 0.68, 1)` 从下方 24px 上滑进入，不再依赖透明度；快速连续切换时第一帧只以起始位移绘制，等新页面真正呈现后的下一帧才启动进入动画（`EntranceClock`），随后由 GPUI 缓存的动画元素播放，不再每帧重建页面，也不会绕过帧率上限。指标卡数字变化时短暂淡入并上移，下载进度条从上一进度平滑过渡到新进度。
- 下拉菜单展开动画为 167ms `ease_out` 高度展开；Toast 200ms 淡入上滑；更新弹窗 250ms 淡入上滑。切换控件、选项、主题卡片与导航项均有 WinUI 风格的按压反馈。
- 动效通过系统 `reduce_motion` 开关统一降级：开启「减少动画」后所有过渡立即完成，不执行位移或展开动画。
- 动效帧率由 `WINUI_MAX_FPS` 与 `WINUI_FRAME_CAP` 控制：自动模式取窗口所在显示器的刷新率（四舍五入并限制在 24–360 fps），不设置 `with_max_fps`，动画直接使用 GPUI 的 VSync 下一帧回调（`window.request_animation_frame()`）。固定模式取设置里的上限；仅当上限低于显示器刷新率时，`winui_animation(...)` 才追加 `with_max_fps(...)` 用定时器节流。显示属性变化时通过 `Window::observe_window_display` 刷新并触发重绘；同时 `inactive_frame_interval = None`，窗口失焦不自动降低刷新。帧率数值只在设置页的「界面与动效」中显示。
- GPUI 在 Windows 上通过 DWM/VSync 呈现，实际帧率不会超过显示器刷新率；界面已移除 180fps 文案与 `Native`、`Rust · GPUI Kit` 标题栏标识。
- 可用 `--frame-benchmark 5` 让窗口连续重绘 5 秒，结果只写入数据目录的 `frame_benchmark.json`，用于高刷新率显示器自查。

折叠侧栏与动效帧率设置：

![折叠侧栏与动效帧率设置](../docs/screenshots/native/settings-collapsed-fps.png)

帧率上限下拉（自动跟随当前显示器或固定常用档位）：

![动效帧率上限下拉](../docs/screenshots/native/fps-dropdown.png)

折叠状态下的图标悬停提示（Argus 式图标动作同时播放）：

![折叠侧栏图标悬停提示](../docs/screenshots/native/sidebar-collapsed-tooltip.png)

Argus 风格按钮、开关与分P/清晰度分段控件（深色主题，橙色强调色）：

![Argus 风格按钮、开关与分段控件](../docs/screenshots/native/download-argus-controls.png)

浅色主题下的同一组控件（强调色、边框与选中胶囊随主题联动）：

![浅色主题 Argus 风格控件](../docs/screenshots/native/download-argus-light.png)

设置页的 Argus 风格开关（关闭为描边轨道，开启为强调色填充）：

![设置页 Argus 风格开关](../docs/screenshots/native/settings-argus-switches.png)

## 运行

推荐使用单文件便携版：

```powershell
.\native\dist\BiliDownloader-portable.exe
```

便携版无需把第三方工具放在 exe 同目录。首次启动会解压内置工具到临时目录，所有设置保存在注册表 `HKCU\Software\AnMokkk_Studio\BiliDownloader`；登录信息、历史和队列保存在 `%LOCALAPPDATA%\AnMokkk_Studio\BiliDownloader`。默认下载目录由系统已知文件夹 `FOLDERID_Videos` 解析为 `Videos\BiliDownloaders`，可在设置中修改。

首次启动准备界面与设置保存提示：

| 准备便携版组件 | 设置已保存 |
| --- | --- |
| ![准备便携版组件](../docs/screenshots/native/portable-preparing.png) | ![设置已保存](../docs/screenshots/native/settings-saved-toast.png) |

设置页默认清晰度下拉菜单：

![默认清晰度下拉菜单](../docs/screenshots/native/settings-quality-dropdown.png)

未登录时自动使用 TV 接口下载 720P，运行日志完整单行显示：

![未登录下载 720P 与修复后的日志](../docs/screenshots/native/download-log-720p.png)

已登录账号显式传入 Cookie，自动选择 4K 超清：

![已登录下载 4K 超清与修复后的日志](../docs/screenshots/native/download-log-4k.png)

单个下载页最近记录与清除：

| 清除前 | 清除后 |
| --- | --- |
| ![最近记录与清除按钮](../docs/screenshots/native/download-recent-history-clear.png) | ![最近记录已清除](../docs/screenshots/native/download-history-cleared.png) |

在仓库根目录双击 `run_native.bat`，或直接运行：

```powershell
.\native\dist\BiliDownloader-portable.exe
```

便携版始终使用 `%LOCALAPPDATA%\AnMokkk_Studio\BiliDownloader` 作为数据目录；设置 `BILIDOWNLOADER_HOME` 可覆盖。工具每次启动按需解压到 `%TEMP%\AnMokkk_Studio\BiliDownloader\portable\<版本>`，不会写入数据目录。

## 构建

本机已验证的环境：

- Rust `stable-x86_64-pc-windows-gnu`（edition 2024）
- MinGW-w64 GCC 16.2.0
- Windows SDK 的 `fxc.exe`（用于 D3D11 着色器编译）
- GPUI Kit 1.2.0

`build.ps1` 会优先复用本机已有的 `.cargo\bin`、`dev\mingw\mingw64\bin`、`dev\rustup\fxc.exe` 与 `dev\bili-gpui-target` 环境。可用环境变量 `MINGW_BIN`、`GPUI_FXC_PATH`、`CARGO_TARGET_DIR` 覆盖。

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\fetch-binaries.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File native\build.ps1
```

脚本会依次运行 38 个单元测试、便携版 Release 构建，再把根目录的 BBDown / ffmpeg / aria2c / curl 及 DLL 追加到 exe 末尾并写入资源尾标，输出 `native\dist\BiliDownloader-portable.exe`。请始终通过 `build.ps1` 生成便携版；直接 `cargo build --features portable` 只得到不含 overlay 的主程序，运行时会提示资源缺失。

只跑测试：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File native\build.ps1 -TestOnly
```

如果本机有 MSVC + Visual Studio Build Tools（GitHub Actions 使用）：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File native\build.ps1 -Toolchain stable-msvc
```

## 可选命令行参数

以下参数用于调试 / 自动化验证，普通使用不需要：

```powershell
BiliDownloader-portable.exe --page download --download-tab queue
BiliDownloader-portable.exe --page login --qr
BiliDownloader-portable.exe --add "BV1GJ411x7h7" --quality "1080P 高清" --start
BiliDownloader-portable.exe --add "BV1GJ411x7h7" --quality mp3 --start
BiliDownloader-portable.exe --frame-benchmark 5
BiliDownloader-portable.exe --page settings --settings-section credentials
BiliDownloader-portable.exe --page settings --settings-section credentials --open-select accent
BiliDownloader-portable.exe --page download --motion-tour
BiliDownloader-portable.exe --page settings --subnav-tour
BiliDownloader-portable.exe --page download --subnav-tour
BiliDownloader-portable.exe --mock-update optional
BiliDownloader-portable.exe --mock-update forced
BiliDownloader-portable.exe --mock-update latest
BiliDownloader-portable.exe --mock-update failed
```

- `--page <home|download|queue|login|settings|about>`：启动页；默认是 `home`，`queue` 为 `download + 下载队列` 的兼容别名。
- `--download-tab <single|queue>`：打开下载页时定位到「单个下载」或「下载队列」。
- `--add <url>`：启动时加入队列，可重复。
- `--quality <BBDown 清晰度或 mp3>`：设置本次启动时表单的清晰度。
- `--video-only`：启动时选中仅视频。
- `--start`：加入后立即开始队列。
- `--qr`：启动时立即请求登录二维码。
- `--frame-benchmark <秒>`：连续重绘并统计实际呈现帧率，结果写入 `frame_benchmark.json` 后退出。
- `--settings-section <paths|download|network|credentials>`：打开设置页时定位到指定分类。
- `--open-select <accent|log|quality|update>`：自动展开指定的 WinUI 风格下拉框；`accent` / `log` / `quality` 位于设置页，`update` 位于关于页。`quality` 需配合 `--page settings --settings-section download` 使用。
- `--motion-tour`：每 1.2 秒自动切换下一个页面，循环 20 次，用于截帧检查左侧导航与页面过渡动效。
- `--subnav-tour`：每 1.2 秒切换当前页面的二级菜单（下载 tab 或设置分类），用于截帧检查二级菜单动画。
- `--mock-update <optional|forced|latest|failed>`：使用本地模拟远端版本验证更新检测。`optional` 为远端 `9.9.9` + `update=n`，`forced` 为远端 `9.9.9` + `update=y`；两者仍读取真实更新渠道 JSON 以验证弹窗渠道按钮。`latest` 为当前版本 + `update=y`，用于验证同版本即使带强制标记也不弹窗、不强制；`failed` 模拟主更新接口请求失败，用于验证启动门禁和退出。

`--quality` 支持与下载页相同的选项，例如 `8K 超高清`、`杜比视界`、`HDR 真彩`、`4K 超清`、`1080P 高帧率`、`1080P 高码率`、`1080P 高清`、`720P 高清`、`480P 清晰`、`360P 流畅`。

## 代码结构

```text
native/
  Cargo.toml             Rust 依赖与 Release 配置
  build.rs               编译期扫描并生成便携版内嵌清单
  build.ps1             测试 + 构建 + 暂存可执行文件
  README.md             本文件
  src/
    main.rs             GPUI 应用入口、窗口与资源加载
    app.rs              原生界面、页面状态、事件循环与队列调度
    bbdown.rs           BBDown 进程、日志 / 进度、MP3 转换、停止任务
    bili.rs             登录检测、昵称、会员判断、扫码登录、远程更新
    portable.rs         便携版工具内嵌、TEMP 解压、已知视频目录与持久化数据
    model.rs            兼容配置、队列 / 历史、参数拼装、进度与更新解析
    util.rs             编码自适应、凭证掩码、路径打开、主题检测、剪贴板
```

## 兼容性

- 所有设置读写 `HKCU\Software\AnMokkk_Studio\BiliDownloader` 的 `Config` 值；首次启动可从旧 `gui_config.json` 自动迁移，未知字段保留。
- `theme_color` 兼容旧预设名和 `#RGB` / `#RRGGBB` 自定义色；新增 `accent_follow_system` 用于「跟随 Windows」。
- 读写现有 `download_history.json` 格式。
- 登录凭证优先读取 `BBDown.data`，其次使用设置里的 Cookie。
- 原生队列保存在 `native_queue.json`；上次退出时还在下载的任务会转为「已停止」，可手动继续。
- 远程公告默认使用 GitHub 国内镜像；此外还有仓库 `main` 分支的 GitHub Raw 清单。国内镜像有多个备选源，测速后自动选用延迟最低的可用镜像；更新渠道读取清单中的 `updatejsonurl`，并同样按所选镜像改写。
- 注册表配置中的 `update_channel`：缺省、未知值或旧版 `domestic` 均按 `github-mirror` 处理；`github-raw` 为 GitHub Raw，`github-mirror` 为 GitHub 国内镜像。`update_mirror` 保存所选镜像 id；为空时首次启动自动测速。旧配置无需手动迁移。
- 旧的 Python / Web UI 已从 `main` 移除，原样保存在 `legacy-python-ui` 分支与 Git 历史中，不参与构建、发布和语言统计。

## 验证记录

- `cargo +stable-gnu test --bin BiliDownloader`：36 / 36 通过。
- 实机 GPUI 窗口验证：首页、下载（单个下载 / 下载队列）、登录（含已有 Cookie 的昵称 / UID / 大会员检测）、设置、关于均正常渲染。
- 未登录状态二维码接口验证：成功获取并绘制二维码。
- 端到端验证：隔离数据目录中通过原生界面队列下载 `BV1GJ411x7h7` 的 MP3，进度显示到 100%，ffmpeg 生成 5,206,582 字节 MP3，队列状态 / 标题 / 输出路径正确。
- 更新逻辑实测：`--mock-update optional` / `forced` 实际读取远端 JSON，可选与强制弹窗均显示「GitHub Releases(推荐)」与「移动云盘(国内用户)」两个渠道按钮；可选弹窗可稍后关闭并在手动检查时重新弹出，强制弹窗点击背景与按 Esc 后仍保持阻断，点「退出」后进程正常结束；`latest`（同版本 + `update=y`）启动与手动检查均不弹窗，只显示「已是最新版本」。
- 启动门禁实测：真实联网启动在检查完成后进入首页；`--mock-update failed` 只显示「无法检测更新」及手动「重试 / 改用另一个通道重试 / 退出」按钮，不渲染主界面，点击退出后进程结束。
- 更新通道实测：关于页下拉框只显示「GitHub Raw（备用）」与「GitHub 国内镜像（默认）」两个选项；选择 GitHub Raw 后在隔离配置中写入 `"update_channel": "github-raw"` 并立即重新检测。
- 系统代理实测：系统代理为 `127.0.0.1:7890` 时，应用通过 reqwest `system-proxy` 读取 Windows Internet Settings；2.4.3 使用 `github-raw` 通道启动成功进入关于页，远端版本与更新日志正常显示，不再出现 `error sending request`。
- 通道恢复实测：启动失败页的「改用……重试」会在 GitHub Raw 与 GitHub 国内镜像之间切换并重新检测；旧 `domestic` 配置按默认国内镜像处理。
- 加载动效实测：连续截取检测期间的图标帧，圆形刷新图标持续旋转；检测完成后恢复静态图标。
- 便携版实测：空目录只放 `BiliDownloader-portable.exe` 即可启动；工具解压到临时目录，设置写入注册表 `HKCU\Software\AnMokkk_Studio\BiliDownloader`。默认下载路径正确解析为系统视频目录的 `BiliDownloaders`；在设置中切换主题保存后，重启便携版仍保持已保存的设置。
- 启动与保存反馈实测：首次启动先显示“正在准备便携版组件”旋转界面，后台解压；设置页点击保存后右下角显示“设置已保存”Toast。
- 帧率自检仍通过 `--frame-benchmark 5` 写入数据文件（当前显示器约 179.58 fps），仅用于内部核对，界面不显示帧率或技术栈标识。
- 外观实测：WinUI 风格主题卡片、12 色色板、强调色来源下拉框和 WinUI 弹层均已实机渲染；手动绿色 `#00CC6A` 与「跟随 Windows」系统强调色都能正确应用到按钮、导航与开关。
- 动效实测：`--motion-tour` 与 `--subnav-tour` 自动轮播并以约 120ms 间隔连续截帧；主导航、下载二级菜单与设置二级菜单的选中胶囊均连续移动，没有选中背景瞬移，文字颜色平滑交叉。
- Argus 动效对齐实测：复用其 Fluent 曲线与 167ms / 250ms 时长后，帧率自检 178.5 fps，设置页二级菜单轮播 179.64 fps；关于页下拉只显示 GitHub Raw 与 GitHub 国内镜像，控件圆角与导航按压反馈符合新的 WinUI 风格。
- 侧栏折叠实测：点击折叠按钮后侧栏收窄为 64px 图标栏，只保留居中图标、折叠按钮、紧凑状态点与主题图标按钮；设置项仍保持选中，折叠状态写入注册表 `sidebar_collapsed = true` 并在重启后保持。折叠态悬停导航图标时右侧显示名称提示（如「下载」），图标同时播放旋转 / 轻推 / 缩放动作。
- 帧率自动识别与调整实测：默认自动模式在 180Hz 显示器上识别为 `180 Hz`，`--frame-benchmark 5` 写出 `"target_fps": 180, "fps_mode": "auto"`，当前构建实测 179.68 fps；页面轮播 179.87 fps，设置二级轮播 179.65 fps。改为固定 60 fps 后显示「60 fps（固定）」并写回 `fps_limit = "60"`，同一自检写出 `"target_fps": 60, "fps_mode": "fixed"`。自动模式不设置 `with_max_fps`，直接跟随 VSync 的下一帧回调；只有固定上限低于显示器刷新率时才使用定时器节流。注意 `--frame-benchmark` 会主动连续重绘，因此其 `fps` 字段表示渲染吞吐，`target_fps` 字段用于核对动画帧率配置。
- 最终构建切换实测：`--motion-tour --frame-benchmark 6` 179.87 fps、`--subnav-tour --frame-benchmark 6` 179.65 fps，连续切换顶层页面与设置二级分类均正常退出、无报错；页面与二级内容进入动画在首帧重新计时后由 GPUI 缓存动画元素播放。
- Argus 控件复用实测：下载页按钮、开关、分P与清晰度改为 Argus 风格的按钮面、开关轨道与抬升胶囊。实际点击 MP3 开关开启（强调色轨道、深色拇指）再关闭、点击「指定分P」（出现分P编号输入）、选择清晰度档位（选中胶囊切换），应用均保持运行；切换橙色强调色后主按钮、开关、选中胶囊与导航强调条全部同步变为橙色；浅色主题下按钮、开关与分段控件对比度正常。
- 清晰度下拉实测：设置页下拉默认选中「自动（最高清晰度）」，并列出 8K 超高清到 360P 流畅的完整档位；选择 4K / 8K 后注册表 `dfn_priority` 写入对应值，点击「保存设置」后仍保持该值；重新选择「自动」后 `dfn_priority` 写回空字符串，下载时回退到从高到低的清晰度优先级列表。
- 最近记录实测：单个下载页预置 3 条记录时显示「清除」按钮；点击后列表变为「暂无下载记录」、计数归零、按钮禁用，`download_history.json` 写回 `[]`。
- 单个下载输入实测：批量粘贴徽标与「每行一个」提示已移除，输入框为单行；单元测试验证多目标文本只保留第一个，下载队列页的批量粘贴保持不变。
- 下载问题修复实测：隔离环境中不登录下载 `BV1fL2LzgEAX`，应用自动切换到 TV 接口并使用内置下载器，队列状态 `success`，输出 15,088,779 字节的 1280×720 HEVC MP4；当前保存的 `BBDown.data` 已失效（nav 返回 `-101 账号未登录`），未登录时 Web 接口只有 480P 是账号权限限制，登录后才能选择 1080P 及以上。
- 日志显示实测：当前任务面板显示最新 10 行日志，每行保持 16px 行高且不参与 flex 压缩，中文和数字完整可读；超长行以省略号结束，不再出现只显示半行文字的问题。
- 便携启动实测：改用以 PE overlay 追加工具资源后，exe 不再把 330MB 工具映射进镜像段；首次启动后重复启动窗口约 0.35 秒可见，5 秒帧率自检 179.8 fps。
- 已登录 4K 下载实测：把当前有效登录凭证复制到隔离数据目录后下载 `BV1afaEzqEFQ`，应用通过 `--cookie` 显式传入凭证并按 `4K 超清` 名称选择视频流；队列状态 `success`，输出 63,992,806 字节的 4096×1856 HEVC 60fps MP4。此前只选择 480P 的原因是 BBDown 不会自动读取数据目录里的 `BBDown.data`，同时旧的优先列表使用了错误的 `4K 超高清` 名称。
- CDN 重试实测：BBDown 手动复现时音频流前两次返回 `403 Forbidden`，第 3 次自动解析后成功；应用侧再增加最多 3 轮重新解析重试，并在最终失败时显示 CDN 403 的真实原因，不再误报为 HTTPS 连接失败。最终 2.4.2 本地构建再次下载 `BV1afaEzqEFQ` 成功，输出 63,992,806 字节。
- GitHub 国内镜像实测：关于页下拉显示「GitHub Raw（备用）」「GitHub 国内镜像（默认）」；清单请求与更新渠道 JSON 均通过所选镜像代理，单元测试验证 Raw URL 会按前缀型镜像或 jsDelivr 规则正确改写。
- 国内镜像测速实测：全新配置首次启动并行测试 6 个候选镜像，自动高亮延迟最低的 `jsDelivr CDN`，但停留在「请确认国内镜像」界面；未确认前注册表 `update_mirror` 保持为空。点击「使用 jsDelivr CDN 并继续」后才写入 `update_mirror=jsdelivr` 并进入关于页。关于页列出各镜像的延迟与失败状态，`ghfast.top` 显示失败，其余可用镜像可点击手动切换；再次启动直接复用已保存的镜像，不重复测速。

## 说明

- 发布由 `.github/workflows/build.yml` 在推送 `v*` 标签时自动运行测试，只构建单文件便携版，并上传 `BiliDownloader-portable.exe` 与 `BiliDownloader-portable.exe.md5` 到 GitHub Release；手动触发可填写已有 `release_tag` 发布，留空只上传 Artifact。
- 项目仅用于学习与个人备份；请只下载你有权保存的内容。
