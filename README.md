# LocalShell Lite

Windows 桌面端轻量 Linux SSH + SFTP 客户端。界面用 React + TypeScript，桌面壳用 Tauri 2，SSH 用 `russh`。

本项目使用 [MIT 许可证](LICENSE)。

在项目根目录 `D:\rust-code\LocalShellLite` 的 PowerShell 中执行下面的命令。

## 准备

首次或依赖变更后安装前端依赖：

```powershell
npm install
```

开发需要 Node.js、Rust 和 WebView2。`npm run tauri dev` 在依赖已安装、Cargo 缓存还在时，会直接使用本机缓存，不会重新下载。

## 启动开发版

```powershell
npm run tauri dev
```

会同时启动 Vite（`http://localhost:1420`）和桌面窗口。调试用的服务器信息放在 `doc/服务器链接.txt`，该文件已被 git 忽略，不要把密码写进源码、日志或提交。

只启动前端：

```powershell
npm run dev
```

## 检查

前端类型检查和构建：

```powershell
npm run build
```

Rust 格式、告警和单元测试，在 `src-tauri` 目录执行：

```powershell
cd src-tauri
cargo fmt --check
cargo clippy -- -D warnings
cargo test
```

## 真实连接检查

这些示例读取 `doc/服务器链接.txt`，不会打印密码。同样在 `src-tauri` 目录执行：

```powershell
cd src-tauri
cargo run --example live_connect
cargo run --example live_shell
cargo run --example live_sftp
cargo run --example live_key
```

- `live_connect`：主机指纹、密码认证、错误密码、指纹变化
- `live_shell`：交互式终端
- `live_sftp`：目录浏览、上传下载、重命名、删除、权限不足
- `live_key`：临时私钥登录，结束后从服务器移除测试公钥

## 重新打包 NSIS 安装包

这台机器访问 `github.com` 下载 NSIS 可能超时。本地已有 NSIS 时，在项目根目录执行：

```powershell
$env:NSIS_PATH = "$env:TEMP\localshell-nsis\nsis-3.13"
npx tauri build --bundles nsis
```

网络能正常下载 NSIS 时，也可以直接：

```powershell
npm run tauri build
```

不要使用 `npm run tauri build -- --bundles nsis`。这条命令会把 `nsis` 传给 Cargo，导致打包失败。

安装包输出位置：

```text
src-tauri\target\release\bundle\nsis\LocalShell Lite_0.1.0_x64-setup.exe
```

## 目录说明

- `src/`：前端界面
- `src-tauri/`：Rust 后端
- `doc/`：需求、界面参考和图标
- `src-tauri\target/`：编译缓存，体积会比较大，可以删除，下次编译会重新生成

用户数据保存在 `%APPDATA%\com.localshell.lite\localshell.db`。密码和私钥口令用当前 Windows 用户的 DPAPI 保护。

## 许可证

LocalShell Lite 以 MIT 许可证发布，全文见仓库根目录的 [LICENSE](LICENSE)。安装后可在程序底部打开“MIT 许可证”查看同一份文本。
