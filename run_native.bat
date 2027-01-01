@echo off
setlocal
cd /d "%~dp0"
if not exist "native\dist\BiliDownloader-portable.exe" (
  echo 未找到 native\dist\BiliDownloader-portable.exe，请先运行 native\build.ps1 构建。
  pause
  exit /b 1
)
start "" "native\dist\BiliDownloader-portable.exe" %*
