# BiliDownloader 原生版

用 **Rust + GPUI Kit** 重写的 BiliDownloader 原生 Windows 桌面程序。它不再启动本地 HTTP 服务或依赖 Python / Edge WebView2，下载、队列、扫码登录、设置和公告更新都由 Rust 直接处理。

界面参考 [Ray-lea/Argus](https://github.com/Ray-lea/Argus)：暗色底、青蓝强调色、左侧导航、纯数字指标卡，以及低干扰的分组卡片。

## 功能

- **原生桌面窗口**：GPUI Kit 1.2 / GPUI，D3D11 渲染，自定义标题栏与固定左侧导航栏；顶层菜单按旧版 Web UI 恢复为「首页 / 下载 / 登录 / 设置 / 关于」，指标卡不使用柱状“心率图”。
- **单文件便携版**：`portable` 特性会把 BBDown、ffmpeg 及 DLL、aria2c、curl 内嵌进 exe；启动时解压到 `%TEMP%\BiliDownloader\portable\<版本>` 并复用，用户配置保存到 `%LOCALAPPDATA%\BiliDownloader`，默认下载到系统视频目录的 `BiliDownloaders`。
- **WinUI 风格动效**：主导航与下载 / 设置二级菜单共用同一套动画：选中胶囊与强调条作为整体以 300ms FastOutSlowIn 曲线滑动，文字颜色 260ms 颜色交叉淡变，页面内容 300ms 向上淡入；指标数字与下载进度条平滑插值。
- **内部动效帧时钟**：所有界面动效统一通过 `Animation::with_max_fps(180)` 调度，并关闭失焦时的 30fps 降频；由 VSync 按显示器刷新率呈现。该帧时钟只用于内部调度，不在标题栏、侧栏、状态栏或关于页显示。
- **WinUI 风格主题设置**：浅色 / 深色 / 跟随系统主题预览卡片、12 个预设强调色（每种都有独立的明暗变体）、旧版 `#RRGGBB` 自定义强调色，以及读取 `HKCU\Software\Microsoft\Windows\DWM\AccentColor` 的「跟随 Windows」模式。
- **强调色全局生效**：导航选中条、按钮、开关、输入光标 / 选区 / 焦点环、进度条与指标卡都会跟随主题色；主按钮前景色按相对亮度自动选择深色或白色文字。
- **WinUI 风格 ComboBox**：强调色来源与登录日志密度使用自绘 GPUI 下拉控件：4px 圆角触发器、6px 圆角浮层、选中项左侧强调条与点击外部关闭。
- **下载与队列**：「下载」页内通过二级菜单切换「单个下载 / 下载队列」，不再把队列拆成顶层菜单；支持粘贴单个或多个链接、BV / av / ep / ss 号、b23.tv 短链，以及批量入队、调整顺序、移除、继续下载。
- **真实进度与日志**：读取 BBDown 的 stdout/stderr，解析百分比与进度条，显示当前进度、最新日志和错误摘要。
- **全部分 P 修复保留**：每条任务都显式传入 `-p ALL`，避免 `ss` / 番剧只下载第 1 集。
- **MP3 模式**：音频下载完成后调用 ffmpeg 转为 MP3，并清理原始音频文件；失败会写入任务消息。
- **跨盘归集**：下载目录与完成后归集目录不同时，自动移动新媒体文件；跨盘符时回退为复制后删除。
- **扫码登录**：直接调用 B 站 passport 接口获取二维码，用 Rust 生成矢量二维码矩阵，轮询扫码状态并写入 `BBDown.data`。
- **登录检测**：只调用 `x/web-interface/nav`，输出关键字段和判断结果；详细 JSON 可在登录页展开。
- **昵称与会员**：显示昵称、UID、等级、凭证来源和会员标签；会员状态仅来自 nav 的 VIP 字段，**不根据清晰度推断**。
- **设置**：兼容旧 `gui_config.json` 字段；路径选择、下载引擎、清晰度、编码、接口、Cookie / Token、主题卡片、强调色、日志密度均可配置。
- **深色 / 浅色 / 跟随系统**：侧栏底部按钮可一键切换并保存。
- **关于与更新**：支持项目、GitHub 仓库、公告 / 日志，以及与旧版一致的版本判断、可选更新弹窗和强制更新阻断逻辑。关于页更新通道为下拉菜单（默认国内域名、备用 GitHub Raw），只使用当前选中的通道；JSON 下载渠道只在更新弹窗出现时展示。
- **本地数据**：无遥测、无账号上传；日志中的 Cookie / Token 会掩码；只保存配置、历史与队列。

## 更新检测与强制更新

- 读取远端公告接口中的 `prog_ver`、`log`、`update`、`url` 与 `updatejsonurl`。版本比较沿用旧版 `_version_tuple` 语义：先把 `-` 转成 `.`，再取每个点分段中的全部数字后逐段比较。
- 每次启动都必须重新联网请求远端公告，不读取任何本地更新缓存；公告与 JSON 请求都发送 `Cache-Control: no-store, no-cache, must-revalidate, max-age=0`、`Pragma: no-cache` 与 `Expires: 0`。
- 启动门禁的加载圆圈、首页 / 关于页「检查更新」按钮在检测中均使用循环旋转的 `Spinner`；检测结束后恢复静态 `RefreshCw` 图标，不会留下持续重绘。
- 检查完成前只显示启动门禁，不渲染主界面；检查成功后才进入首页，并启动登录检测、`--qr` 扫码登录或 `--start` 队列。主公告接口无法访问时停留在「无法检测更新」门禁；失败页不会自动切换通道，但提供手动「重试」「改用另一个通道重试」和「退出」，必须检测成功才会进入主界面。
- 关于页「当前通道」使用与设置页相同的 WinUI 下拉控件：默认选择「国内域名（默认）」，备选「GitHub Raw（备用）」。选择写入 `gui_config.json` 的 `update_channel`（`domestic` / `github-raw`），并立即用新通道重新检测。
- 更新请求只使用当前选中的通道，不会自动回退到另一个通道。选择 GitHub Raw 时只请求 Raw 清单；若镜像未发布导致 403 / 404，检测结果记为失败，清空旧公告、版本信息、日志与更新渠道并显示错误。启动门禁同样严格使用当前选中通道。
- 只有 `prog_ver` 非空且确实高于当前版本时才是可用更新；`update` 去除空白并忽略大小写后等于 `y` 时，才把该可用更新判定为强制更新。
- 版本相同、更旧或为空时，即使 `update=y` 也不更新、不强制。版本更新但 `update != y` 时为可选更新。
- `updatejsonurl` 指向的 JSON 渠道只在确实检测到新版本时才读取；关于页不展示这些下载渠道，只显示更新通道下拉菜单。可选 / 强制更新弹窗才显示 JSON 渠道，读取失败时回退默认地址。
- 启动后的首次自动检查：强制更新弹出不可关闭的「需要更新」弹窗，只有「退出」或更新入口；可选更新弹出「发现新版本」，可稍后、关闭或前往下载。
- 强制弹窗没有关闭按钮，点击遮罩背景与按 Esc 均不会关闭；背景交互被阻断。更新地址优先使用 `updatejsonurl` 指向的 JSON 文件，按 `urlNname` 显示每个渠道（当前为 GitHub Releases 与移动云盘）并打开对应 `urlN`；缺失或获取失败时回退到公告中的 `url`；两者都缺失时提示「更新地址缺失，请联系作者」。
- 手动「检查更新」不受“已展示”状态限制：可选或强制弹窗都会重新弹出；已是最新时只提示「已是最新版本」；成功启动后的手动检查失败只提示，不会退出。启动阶段的检查失败则阻断启动。
- 开发参数 `--mock-update optional|forced|latest|failed` 可在不发主公告请求的情况下验证以上流程；其中 `optional` / `forced` 仍会请求真实更新渠道 JSON，用于检查弹窗是否显示 `GitHub Releases(推荐)` 与 `移动云盘(国内用户)`。

GitHub Raw 备用入口：

- 国内域名：`https://api2.nzs233.xyz/bilidown.txt`
- GitHub Raw：`https://raw.githubusercontent.com/AnMo2077/bbdown_gui/main/bilidown.txt`
- Raw 镜像文件位于仓库根目录的 `bilidown.txt` 与 `update-links.json`；其中 Raw 清单的 `updatejsonurl` 指向 Raw 版渠道 JSON。两个文件需要提交并推送到 `main` 分支后，备用地址才会生效。

启动检查失败时的门禁界面：

![启动更新检查失败](../docs/screenshots/native/startup-failed.png)

关于页的更新通道下拉菜单：

![更新通道下拉菜单](../docs/screenshots/native/about-update-channel.png)

GitHub Raw 不可用时的严格失败状态（不显示旧日志）：

![GitHub Raw 检测失败](../docs/screenshots/native/about-update-failed.png)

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

实机截图中，登录页已与现有 `gui_config.json` 的 Cookie 成功联动并显示昵称 / UID / 大会员标签；扫码接口已成功生成二维码。

### 主题与强调色

- 外观设置位于「设置 → 凭证与外观」。三种主题卡片都绘制独立的微缩预览：左侧导航、内容卡片、强调色按钮与开关。
- 色板包含青蓝、Windows 蓝、靛蓝、紫罗兰、品红、玫红、赤红、橙色、琥珀、绿色、青绿、灰蓝；选中色以描边圈和对比色对勾标识。
- `theme_color` 继续兼容旧版的 `blue` / `purple` / `green` / `orange`，也支持 `#RGB` / `#RRGGBB` 自定义色值；`accent_follow_system = true` 时优先读取 Windows 系统强调色。
- 主题与强调色在点击后立即应用并保存；其它字段仍通过「保存设置」提交。
- 系统强调色读取当前机器的 `#00CC6A` 绿色，与色板中的「绿色」预设对应；选择「跟随 Windows」后仍可一键切回手动选择。

### 动效

- 左侧导航模仿 WinUI NavigationView：选中胶囊（背景与左侧强调条）作为同一层在上一项与当前项之间滑动，不再让背景瞬移；滑动曲线为 `cubic-bezier(0.1, 0.9, 0.2, 1.0)`（FastOutSlowIn），时长 300ms。
- 下载页「单个下载 / 下载队列」和设置页分类共用同一个 `secondary_nav_item` / `secondary_selection` 组件：选中胶囊 300ms 滑动，文字颜色 260ms 交叉淡变，二级内容 300ms 向上淡入。旧版「下载与队列拆成两个顶层菜单」的结构已移除。
- 导航文字与图标在 260ms 内交叉淡变：进入项从次级文字 / 弱化图标过渡到主文字 / 强调色，离开项反向过渡；所有标签使用固定字重，避免选中时文字宽度跳动。
- 页面切换改为 WinUI `EntranceNavigationTransitionInfo` 风格：内容 300ms 从下方 18px 向上淡入，不再水平位移；指标卡数字变化时短暂淡入并上移；下载进度条从上一进度平滑过渡到新进度。
- 动效内部通过 `MOTION_TARGET_FPS` 与 `with_max_fps(180)` 控制调度上限；同时 `inactive_frame_interval = None`，窗口失焦不自动降低刷新。这些数值不显示在界面上。
- GPUI 在 Windows 上通过 DWM/VSync 呈现，实际帧率不会超过显示器刷新率；界面已移除 180fps 文案与 `Native`、`Rust · GPUI Kit` 标题栏标识。
- 可用 `--frame-benchmark 5` 让窗口连续重绘 5 秒，结果只写入数据目录的 `frame_benchmark.json`，用于高刷新率显示器自查。

## 运行

推荐使用单文件便携版：

```powershell
.\native\dist\BiliDownloader-portable.exe
```

便携版无需把第三方工具放在 exe 同目录。首次启动会解压内置工具到临时目录，配置、登录信息、历史和队列保存在 `%LOCALAPPDATA%\BiliDownloader`；后续启动会复用设置。默认下载目录由系统已知文件夹 `FOLDERID_Videos` 解析为 `Videos\BiliDownloaders`，可在设置中修改。

普通版直接从仓库运行：

在仓库根目录双击 `run_native.bat`，或直接运行：

```powershell
.\native\dist\BiliDownloader.exe
```

程序会从以下位置寻找数据目录：

1. 环境变量 `BILIDOWNLOADER_HOME`；
2. 可执行文件所在目录（如果已有 `BBDown.exe` 或 `gui_config.json`）；
3. 从可执行文件向上查找包含 `BBDown.exe` 与 `gui_config.json` 的目录；
4. 当前工作目录；
5. 最后回退到可执行文件目录。

因此在仓库中放在 `native\dist\` 的可执行文件会使用仓库根目录的 `gui_config.json`、`BBDown.exe`、ffmpeg 与 `Downloads`。 

> 普通版可执行文件本身不含 BBDown / ffmpeg；便携版内嵌这些工具。

## 构建

本机已验证的环境：

- Rust `stable-x86_64-pc-windows-gnu`（edition 2024）
- MinGW-w64 GCC 16.2.0
- Windows SDK 的 `fxc.exe`（用于 D3D11 着色器编译）
- GPUI Kit 1.2.0

`build.ps1` 会优先复用本机已有的 `.cargo\bin`、`dev\mingw\mingw64\bin`、`dev\rustup\fxc.exe` 与 `dev\bili-gpui-target` 环境。可用环境变量 `MINGW_BIN`、`GPUI_FXC_PATH`、`CARGO_TARGET_DIR` 覆盖。

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File native\build.ps1
```

脚本会依次运行 28 个单元测试、Release 构建，并复制到 `native\dist\BiliDownloader.exe`。

只跑测试：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File native\build.ps1 -TestOnly
```

如果本机有 MSVC + Visual Studio Build Tools：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File native\build.ps1 -Toolchain stable-msvc

# 构建单文件便携版
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\fetch-binaries.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File native\build.ps1 -Portable
```

也可以直接使用 Cargo：

```powershell
$env:CARGO_TARGET_DIR = "C:\Users\<you>\dev\bili-gpui-target"
cargo +stable-gnu build --release --manifest-path native\Cargo.toml
```

## 可选命令行参数

以下参数用于调试 / 自动化验证，普通使用不需要：

```powershell
BiliDownloader.exe --page download --download-tab queue
BiliDownloader.exe --page login --qr
BiliDownloader.exe --add "BV1GJ411x7h7" --quality "1080P 高清" --start
BiliDownloader.exe --add "BV1GJ411x7h7" --quality mp3 --start
BiliDownloader.exe --frame-benchmark 5
BiliDownloader.exe --page settings --settings-section credentials
BiliDownloader.exe --page settings --settings-section credentials --open-select accent
BiliDownloader.exe --page download --motion-tour
BiliDownloader.exe --page settings --subnav-tour
BiliDownloader.exe --page download --subnav-tour
BiliDownloader.exe --mock-update optional
BiliDownloader.exe --mock-update forced
BiliDownloader.exe --mock-update latest
BiliDownloader.exe --mock-update failed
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
- `--open-select <accent|log|update>`：自动展开指定的 WinUI 风格下拉框；`accent` / `log` 位于设置页，`update` 位于关于页。
- `--motion-tour`：每 1.2 秒自动切换下一个页面，循环 20 次，用于截帧检查左侧导航与页面过渡动效。
- `--subnav-tour`：每 1.2 秒切换当前页面的二级菜单（下载 tab 或设置分类），用于截帧检查二级菜单动画。
- `--mock-update <optional|forced|latest|failed>`：使用本地模拟远端版本验证更新检测。`optional` 为远端 `9.9.9` + `update=n`，`forced` 为远端 `9.9.9` + `update=y`；两者仍读取真实更新渠道 JSON 以验证弹窗渠道按钮。`latest` 为当前版本 + `update=y`，用于验证同版本即使带强制标记也不弹窗、不强制；`failed` 模拟主更新接口请求失败，用于验证启动门禁和退出。

`--quality` 支持与下载页相同的选项，例如 `8K 超高清`、`4K 超高清`、`1080P 高码率`、`1080P 高清`、`720P 高清`、`480P 清晰`、`360P 流畅`。

## 代码结构

```text
native/
  Cargo.toml             Rust 依赖与 Release 配置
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

- 读取 / 写回现有 `gui_config.json`，未知字段会保留。
- `theme_color` 兼容旧预设名和 `#RGB` / `#RRGGBB` 自定义色；新增 `accent_follow_system` 用于「跟随 Windows」。
- 读写现有 `download_history.json` 格式。
- 登录凭证优先读取 `BBDown.data`，其次使用设置里的 Cookie。
- 原生队列保存在 `native_queue.json`；上次退出时还在下载的任务会转为「已停止」，可手动继续。
- 远程公告首选接口为 `https://api2.nzs233.xyz/bilidown.txt`，另一内置入口为仓库 `main` 分支的 GitHub Raw 清单；更新渠道读取清单中的 `updatejsonurl`。
- `gui_config.json` 新增 `update_channel`：缺省或未知值按 `domestic` 处理，`github-raw` 为首选 GitHub Raw。旧配置无需手动迁移。
- 旧的 Python / Web UI 版本继续保留在 `app/`、`gui.py`、`installer/` 与 `tests/`，但原生版不会启动它，也不参与发布构建和 GitHub 语言统计。

## 验证记录

- `cargo +stable-gnu test --bin BiliDownloader`：28 / 28 通过。
- 实机 GPUI 窗口验证：首页、下载（单个下载 / 下载队列）、登录（含已有 Cookie 的昵称 / UID / 大会员检测）、设置、关于均正常渲染。
- 未登录状态二维码接口验证：成功获取并绘制二维码。
- 端到端验证：隔离数据目录中通过原生界面队列下载 `BV1GJ411x7h7` 的 MP3，进度显示到 100%，ffmpeg 生成 5,206,582 字节 MP3，队列状态 / 标题 / 输出路径正确。
- 更新逻辑实测：`--mock-update optional` / `forced` 实际读取远端 JSON，可选与强制弹窗均显示「GitHub Releases(推荐)」与「移动云盘(国内用户)」两个渠道按钮；可选弹窗可稍后关闭并在手动检查时重新弹出，强制弹窗点击背景与按 Esc 后仍保持阻断，点「退出」后进程正常结束；`latest`（同版本 + `update=y`）启动与手动检查均不弹窗，只显示「已是最新版本」。
- 启动门禁实测：真实联网启动在检查完成后进入首页；`--mock-update failed` 只显示「无法检测更新」及手动「重试 / 改用另一个通道重试 / 退出」按钮，不渲染主界面，点击退出后进程结束。
- 更新通道实测：关于页下拉框展开显示「国内域名（默认）」与「GitHub Raw（备用）」两个选项；选择 GitHub Raw 后在隔离配置中写入 `"update_channel": "github-raw"` 并立即重新检测。由于 Raw 镜像尚未推送到远端，本次验证显示检测失败、远端版本为「—」，旧公告与更新日志被清空，未从国内域名回退取数据。
- 通道恢复实测：用 `github-raw` 配置启动并等待 Raw 检查失败，点击「改用国内域名（默认）重试」后配置写回 `domestic`，随后成功进入首页。
- 加载动效实测：连续截取检测期间的图标帧，圆形刷新图标持续旋转；检测完成后恢复静态图标。
- 便携版实测：空目录只放 `BiliDownloader-portable.exe` 即可启动；工具解压到隔离 TEMP 的 `BiliDownloader\portable\2.3.0`，配置写入隔离 `LOCALAPPDATA\BiliDownloader`。默认下载路径正确解析为系统视频目录的 `BiliDownloaders`；在设置中切换主题保存后，重启便携版仍保持已保存的设置。
- 帧率自检仍通过 `--frame-benchmark 5` 写入数据文件（当前显示器约 179.58 fps），仅用于内部核对，界面不显示帧率或技术栈标识。
- 外观实测：WinUI 风格主题卡片、12 色色板、强调色来源下拉框和 WinUI 弹层均已实机渲染；手动绿色 `#00CC6A` 与「跟随 Windows」系统强调色都能正确应用到按钮、导航与开关。
- 动效实测：`--motion-tour` 与 `--subnav-tour` 自动轮播并以约 120ms 间隔连续截帧；主导航、下载二级菜单与设置二级菜单的选中胶囊均连续移动，没有选中背景瞬移，文字颜色平滑交叉。

## 说明

- 发布由 `.github/workflows/build.yml` 在推送 `v*` 标签时自动运行测试，构建普通版与单文件便携版，并上传两者的 exe 与 `.md5` 到 GitHub Release；手动触发可填写已有 `release_tag` 发布，留空只上传 Artifact。
- 项目仅用于学习与个人备份；请只下载你有权保存的内容。
