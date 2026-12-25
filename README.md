# LocalShell Lite

Windows 桌面端轻量 Linux SSH + SFTP 客户端。界面用 React + TypeScript，桌面壳用 Tauri 2，SSH 用 `russh`。

本项目使用 [MIT 许可证](LICENSE)。

## 功能特性

- **SSH 连接**：支持密码认证和密钥认证，提供主机指纹验证
- **交互式终端**：支持远程 shell 访问，可调整终端大小
- **SFTP 文件管理**：目录浏览、上传下载、创建文件/文件夹、重命名、删除
- **主机管理**：分组管理多台主机，支持主机指纹 known hosts
- **系统监控**：实时获取远程主机的 CPU、内存使用情况
- **数据传输监控**：上传下载进度实时显示
- **安全存储**：密码和私钥口令用 Windows DPAPI 保护

## 环境要求

- Node.js
- Rust
- WebView2（Tauri 2 需要）

## 快速开始

### 安装依赖

首次或依赖变更后安装前端依赖：

```powershell
npm install
```

### 启动开发版

```powershell
npm run tauri dev
```

会同时启动 Vite（`http://localhost:1420`）和桌面窗口。

只启动前端：

```powershell
npm run dev
```

## 项目检查

### 前端构建

```powershell
npm run build
```

### Rust 检查

在 `src-tauri` 目录执行：

```powershell
cd src-tauri
cargo fmt --check
cargo clippy -- -D warnings
cargo test
```

## 示例程序

在 `src-tauri` 目录执行，验证真实 SSH/SFTP 连接：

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
- `live_key`：临时私钥登录，测试结束后从服务器移除测试公钥

## 构建发布

### NSIS 安装包

```powershell
npx tauri build --bundles nsis
```

安装包输出位置：

```
src-tauri\target\release\bundle\nsis\LocalShell Lite_0.1.0_x64-setup.exe
```

正式 Windows 安装包通过 Git Tag 触发 GitHub Actions 构建，再经 SignPath Foundation 签名后发布到 GitHub Releases。配置步骤见 [docs/windows-signing.md](docs/windows-signing.md)。

## Code signing policy

Free code signing provided by SignPath.io, certificate by SignPath Foundation.

- Committers and reviewers: [chiyin52u](https://github.com/chiyin52u)
- Approvers: [chiyin52u](https://github.com/chiyin52u)

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

Windows 安装包的构建、签名和验证说明见 [docs/windows-signing.md](docs/windows-signing.md)。

## 目录结构

- `src/`：前端界面（React + TypeScript）
- `src-tauri/`：Rust 后端
  - `src/ssh.rs`：SSH 连接处理
  - `src/sftp.rs`：SFTP 文件操作
  - `src/terminal.rs`：终端会话管理
  - `src/store.rs`：SQLite 数据存储
  - `src/secrets.rs`：Windows DPAPI 加密
  - `src/metrics.rs`：远程主机性能采样
- `doc/`：需求、界面参考和图标

## 数据存储

用户数据保存在 `%APPDATA%\com.localshell.lite\localshell.db`。密码和私钥口令用当前 Windows 用户的 DPAPI 保护。

## 许可证

LocalShell Lite 以 MIT 许可证发布，全文见仓库根目录的 [LICENSE](LICENSE)。安装后可在程序底部打开"MIT 许可证"查看同一份文本。