# BiliDownloader

![Build](https://github.com/AnMo2077/bbdown_gui/actions/workflows/build.yml/badge.svg)

Windows 下的 B 站视频下载器，当前主版本为 **Rust + GPUI Kit** 原生桌面程序。

## 简介

- 原生 Windows x64 界面，不启动本地 HTTP 服务，不依赖 Python / Edge WebView2。
- 支持单个 / 批量队列下载、BV / av / ep / ss、b23.tv 短链、全部分 P、MP3 转码、跨盘归集、扫码登录与会员检测。
- 设置页清晰度为下拉菜单：可选「自动（最高清晰度）」或指定清晰度，自动会按当前账号可用画质选择最高档；下载时会把应用验证过的登录 Cookie 显式传给 BBDown，已登录可选 4K / 1080P 及以上，未登录时自动使用 TV 接口（最高 720P）。
- 下载默认使用 BBDown 内置下载器，避免 aria2c 连接失败；便携资源以 overlay 形式打包，后续启动更快，运行日志单行显示并自动省略超长内容。
- 支持深色 / 浅色 / 跟随系统、WinUI 风格主题和动效、可折叠为图标栏的侧栏、动效帧率自动跟随显示器 VSync 刷新率或手动固定上限；按钮、开关、分P / 清晰度分段控件复用 Argus 风格并与强调色联动；包含公告与更新检查。
- 每次启动必须联网检测更新，不读取本地更新缓存；更新失败不进入主界面。关于页提供「GitHub Raw（备用）」与「GitHub 国内镜像（默认）」下拉通道，默认使用国内镜像；首次启动会自动测速并停留在结果界面，确认后继续，测速结果也可在关于页查看和手动切换。
- 更新检查与公告请求会自动使用 Windows 系统代理（读取 Internet Settings），因此开启代理软件时 GitHub Raw 通道也能正常访问。
- 旧版 Python / Web UI 已从 `main` 移除，原样保存在 `legacy-python-ui` 分支；默认分支仅保留 Rust 原生便携版。
- 更多实现与更新规则见 [native/README.md](native/README.md)。

## 构建

要求：Windows 10/11 x64、Rust stable（edition 2024）、Windows SDK 的 `fxc.exe`。MSVC 构建需要 Visual Studio Build Tools；GNU 构建需要 MinGW-w64。

```powershell
# 下载运行时内嵌所需的第三方工具
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\fetch-binaries.ps1

# GNU 工具链：运行测试并构建单文件便携版
powershell -NoProfile -ExecutionPolicy Bypass -File native\build.ps1

# MSVC 工具链（GitHub Actions 使用）
powershell -NoProfile -ExecutionPolicy Bypass -File native\build.ps1 -Toolchain stable-msvc

# 只运行测试
powershell -NoProfile -ExecutionPolicy Bypass -File native\build.ps1 -TestOnly
```

- 便携版：`native/dist/BiliDownloader-portable.exe`（内嵌 BBDown、ffmpeg 及其 DLL、aria2c、curl）
- 单元测试：38 项
- Release 由 GitHub Actions 自动构建，流程见 [.github/workflows/build.yml](.github/workflows/build.yml)。

### 发布

推送 `v*` 标签会自动运行测试、构建并发布 GitHub Release：

```powershell
git tag v2.4.4
git push origin v2.4.4
```

- 标签必须与 `native/Cargo.toml` 的 `version` 及 `native/src/model.rs` 的 `APP_VERSION` 一致，格式为 `v<版本>`。
- Release 仅附带 `BiliDownloader-portable.exe` 与 `BiliDownloader-portable.exe.md5`，正文包含 MD5。
- 在 Actions 页面手动触发时可填写 `release_tag` 发布已有标签；留空则只上传 Artifact。
- 推送分支、Pull Request 和手动触发不带标签时只运行测试、构建并上传 Artifact。

## 使用

1. 从 [Releases](https://github.com/AnMo2077/bbdown_gui/releases) 下载 `BiliDownloader-portable.exe` 与 `BiliDownloader-portable.exe.md5`。只下载并运行这一个 exe 即可，无需手工放入 BBDown、ffmpeg 等工具。
2. 校验文件：

```powershell
Get-FileHash .\BiliDownloader-portable.exe -Algorithm MD5
```

3. 便携版首次启动会先显示“正在准备便携版组件”，后台将内置工具解压到 `%TEMP%\AnMokkk_Studio\BiliDownloader\portable\<版本>`；临时目录已存在且文件完整时直接复用，运行时不要求 exe 与工具同目录。
4. 所有设置保存在注册表 `HKCU\Software\AnMokkk_Studio\BiliDownloader`；登录信息、历史与队列保存在 `%LOCALAPPDATA%\AnMokkk_Studio\BiliDownloader`，后续启动会继续使用。点击「保存设置」后右下角会显示“设置已保存”提示。默认下载目录为系统「视频」文件夹下的 `BiliDownloaders`，可在「设置 → 下载目录」修改并保存。
5. 仓库中可直接运行 `run_native.bat` 启动便携版。
6. 更新通道在「关于 → 当前通道」切换；GitHub Raw 与 GitHub 国内镜像都需要 `bilidown.txt` 与 `update-links.json` 已推送到 `main`。国内镜像内置多个备选，首次启动测速后需确认镜像才会继续；关于页也可点击「重新测速」查看延迟并选择。

## 结构

```text
native/
  src/app.rs          界面、页面状态、事件循环、队列调度
  src/bili.rs         登录、会员、扫码、远程更新请求
  src/bbdown.rs       BBDown 进程、日志 / 进度、MP3 转换
  src/portable.rs     便携版工具内嵌、TEMP 解压、路径与持久化数据目录
  src/model.rs        配置、队列、历史、参数与更新解析
  src/util.rs         编码、掩码、路径、主题、剪贴板
  build.rs            编译期生成便携版内嵌工具清单
  build.ps1           测试 + Release 构建
  Cargo.toml          Rust 依赖与版本
.github/workflows/    GitHub Actions 构建 / Release
bilidown.txt          GitHub Raw 更新清单镜像
update-links.json     GitHub Raw 更新渠道镜像
run_native.bat        从仓库目录启动便携版
```

## 许可与免责声明

- 原生版代码按 `native/Cargo.toml` 中声明的 MIT 许可提供。
- BBDown、FFmpeg、aria2c、curl、Rust、GPUI Kit 等第三方组件遵循各自许可，其版权归各自作者所有。
- 本项目仅用于学习与个人备份；请只下载你有权保存的内容，遵守 B 站用户协议与当地法律。项目与哔哩哔哩无关联。

## 边界

- 仅支持 Windows x64；只发布内嵌 `BBDown.exe`、`ffmpeg.exe` 及其 DLL、`aria2c.exe`、`curl.exe` 的单文件便携版。
- 便携版需要可写的临时目录；TEMP 被清理后会在下次启动重新解压工具。用户设置在注册表 `HKCU\Software\AnMokkk_Studio\BiliDownloader` 中保留，登录信息、历史和队列位于 `%LOCALAPPDATA%\AnMokkk_Studio\BiliDownloader`。
- 应用无遥测、无账号上传、不安装服务、不写自启动项；日志中的 Cookie / Token 会掩码。
- 更新检查为强制联网门禁，没有本地缓存；全通道不可用时不会进入主界面。
- 更新检测只使用当前选中的通道（GitHub Raw / GitHub 国内镜像），国内镜像通道内按所选镜像源请求；首次启动自动测速并暂停等待确认。失败时清空旧公告、版本信息、日志与更新渠道，不自动切换通道。
- 更新下载渠道来自远端 `updatejsonurl` 指向的 JSON，只在版本更新弹窗中显示。
- 旧版 Python / Web UI 仅保存在 `legacy-python-ui` 分支与 Git 历史中，不参与 `main` 的构建、发布和语言统计。
