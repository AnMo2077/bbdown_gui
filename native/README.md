# BiliDownloader 原生版

Windows x64 桌面客户端，使用 Rust 和 GPUI Kit 构建。[使用说明、运行边界与许可](../README.md)

## 构建

从仓库根目录[准备依赖并打包](../README.md#构建)。在 `native` 目录下可单独运行开发检查：

```powershell
cargo +stable-gnu check --features portable
cargo +stable-gnu test --bin BiliDownloader
```

## 使用

```powershell
.\dist\BiliDownloader-portable.exe --page download --download-tab queue
.\dist\BiliDownloader-portable.exe --page settings --settings-section network
```

## 结构

```text
src/main.rs       应用入口与窗口
src/app.rs        界面、导航与队列调度
src/bili.rs       登录、镜像测速与更新请求
src/bbdown.rs     下载进程、进度与转码
src/model.rs      配置、队列、历史与版本解析
src/portable.rs   便携组件与数据目录
src/util.rs       编码、路径与剪贴板
build.rs          生成内置工具清单
build.ps1         测试、构建与打包
```
