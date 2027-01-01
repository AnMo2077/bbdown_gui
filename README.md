# BiliDownloader

## 简介

基于 Rust、GPUI Kit 和 BBDown 的 Windows 视频下载器。支持扫码登录、清晰度选择、单个下载、批量队列、全部分 P 和 MP3 转码。

## 使用

1. 从 [Releases](https://github.com/AnMo2077/bbdown_gui/releases) 下载并运行 `BiliDownloader-portable.exe`。首次启动时，确认测速选出的更新镜像。
2. 在「下载 → 单个下载」粘贴视频链接或 BV、av、ep、ss 号。批量任务使用「下载队列」。
3. 在「设置 → 路径与工具」修改下载目录，在「下载与处理」选择清晰度。默认保存到系统「视频」目录下的 `BiliDownloaders`。
4. 如需登录，在「登录」页扫码。更新通道与镜像测速位于「设置 → 网络与接口」。

## 构建

准备 Windows x64、Rust stable（Edition 2024）、Windows SDK 的 `fxc.exe` 和 MinGW-w64。在仓库根目录运行：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\fetch-binaries.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File native\build.ps1
```

输出：`native\dist\BiliDownloader-portable.exe`。仅测试时追加 `-TestOnly`；使用 Visual Studio Build Tools 时追加 `-Toolchain stable-msvc`。

## 结构

```text
native/src/             Rust 源码
native/build.ps1        测试与便携版打包
scripts/                第三方工具下载脚本
.github/workflows/      自动构建与发布
bilidown.txt            公告与版本清单
update-links.json       更新下载地址
run_native.bat          启动已构建的便携版
```

## 边界

- 支持 Windows 10/11 x64，首次运行需解压内置工具。每次启动需联网完成更新检查。
- 可用清晰度取决于视频和账号权限。请只下载有权保存的内容。
- 设置保存在 `HKCU\Software\AnMokkk_Studio\BiliDownloader`，登录数据、历史与队列位于 `%LOCALAPPDATA%\AnMokkk_Studio\BiliDownloader`。

## 许可

项目代码采用 [MIT 许可](native/Cargo.toml)。第三方组件遵循各自许可。本项目与哔哩哔哩无关联。
