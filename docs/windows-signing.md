# Windows 自动构建、SignPath 签名与 GitHub Releases

本文说明 LocalShell Lite 的 Windows 安装包如何在 GitHub Actions 中构建、交给 SignPath Foundation 签名，并在签名验证通过后发布到 GitHub Releases。

当前仓库还没有 SignPath 账号、Organization ID、Project Slug、Signing Policy 或 API Token。这些值必须在 SignPath 和 GitHub 网页后台填写，不能编造，也不能写进代码。

## 1. 现有构建方式

- 前端：`npm run build`（`tsc && vite build`）
- 桌面打包：`npx tauri build --bundles nsis`（GitHub Actions 使用 `npm run tauri -- build --bundles nsis`）
- 安装包输出：`src-tauri\target\release\bundle\nsis\LocalShell Lite_<version>_x64-setup.exe`
- 应用版本以 `src-tauri/tauri.conf.json` 的 `version` 为准，目前是 `0.1.0`
- 本次改动前，仓库里没有现成的 GitHub Actions 工作流

正式发布只接受已签名并通过 Authenticode 验证的安装包。未签名文件只会作为 GitHub Actions Artifact 保存，不会作为正式下载文件上传到 Release。

## 2. 工作流说明

| 文件 | 作用 |
| --- | --- |
| `.github/workflows/ci.yml` | `main` 推送和 Pull Request 时做前端构建、`cargo clippy`、`cargo test` |
| `.github/workflows/windows-release.yml` | 构建 Windows NSIS 安装包；正式 Tag 再走 SignPath 签名、验证和 Release 发布 |

`windows-release.yml` 的触发条件：

- 手动运行 `workflow_dispatch`：只构建并上传未签名 Artifact，用于验证自动构建
- 推送 Tag：`v0.1.0` 或 `0.1.0` 这种版本 Tag

Tag 去掉可选的 `v` 前缀后，必须等于 `src-tauri/tauri.conf.json` 里的版本号。仓库里已有的 `0.1` 这类非三段版本号不会触发正式发布。

工作流分成三个 Job，全部使用 GitHub 托管的 `windows-latest`：

1. `build`：`npm ci`、安装 Rust stable、执行现有 Tauri NSIS 构建，上传未签名安装包 Artifact
2. `sign`：仅正式 Tag 运行。检查 SignPath 配置，提交签名请求，等待人工审批，下载已签名文件并验证
3. `publish`：再次验证签名后，把已签名 EXE 上传到对应 GitHub Release

权限按最小必要原则设置：构建和签名只读仓库；只有发布 Job 拥有 `contents: write`。

## 3. SignPath 后台配置

申请入口：[https://signpath.org/apply.html](https://signpath.org/apply.html)

SignPath Foundation 免费证书签发给 SignPath Foundation 本身。每次正式签名都需要人工审批，并且必须使用 GitHub Trusted Build System。不要关闭可信构建验证，也不要改用自托管 Runner 去签正式包。

获批后按下面顺序配置。所有 slug 和 ID 都以 SignPath 后台实际显示为准。

1. 打开 [https://app.signpath.io](https://app.signpath.io)，进入获批后的 Organization。
2. 记下 Organization ID，稍后写入 GitHub Variable `SIGNPATH_ORGANIZATION_ID`。
3. 创建 CI User，授予该项目的 Submitter 权限，生成 API Token。Token 只保存到 GitHub Secret `SIGNPATH_API_TOKEN`。
4. 安装 SignPath GitHub App，并授权访问 `chiyin52u/LocalShellLite`。
5. 把预定义 Trusted Build System `GitHub.com` 加到 Organization，并链接到本项目。
6. 创建 Project，建议 slug 使用 `localshell-lite`。如果后台生成了不同 slug，以实际值为准，并写入 `SIGNPATH_PROJECT_SLUG`。
7. 创建 Artifact Configuration，slug 建议为 `windows-nsis-installer`。把仓库中的 `.signpath/windows-nsis-installer.xml` 全文粘贴进去。
8. 先用测试证书和测试策略验证流程。测试策略常见名字是 `test-signing`，只能用于试跑，不能用于正式发布。
9. 证书签发后，创建正式签名策略，并打开：
   - Trusted Build System 验证
   - 每次签名请求的人工审批
10. 把正式策略 slug 写入 `SIGNPATH_SIGNING_POLICY_SLUG`。工作流会拒绝 slug 中包含 `test` 的策略。

Artifact Configuration 必须使用 `<zip-file>` 作为根节点，因为 `actions/upload-artifact` 默认会把文件打成 ZIP。当前安装包的产品名是 `LocalShell Lite`，产品版本和文件版本都是应用版本号。

## 4. GitHub Secrets 和 Variables

在仓库页面打开 **Settings → Secrets and variables → Actions**。

Secret：

| 名称 | 值 |
| --- | --- |
| `SIGNPATH_API_TOKEN` | SignPath CI User 的 API Token |

Variables：

| 名称 | 值 |
| --- | --- |
| `SIGNPATH_ORGANIZATION_ID` | SignPath Organization ID |
| `SIGNPATH_PROJECT_SLUG` | SignPath 项目 slug |
| `SIGNPATH_SIGNING_POLICY_SLUG` | 正式签名策略 slug |
| `SIGNPATH_ARTIFACT_CONFIGURATION_SLUG` | Artifact Configuration slug，建议与后台保持一致 |

不要把 Token、证书或私钥提交到仓库。本方案的私钥只保存在 SignPath HSM 中。

在这些值填写完成前，可以手动运行 **Windows Release** 工作流，确认 NSIS 安装包能在 GitHub 托管的 Windows Runner 上生成。此时不会签名，也不会发布 Release。

## 5. 首次申请和人工审批

1. 确认仓库公开、使用 MIT 许可证、README 已说明功能和下载方式。
2. 按 SignPath Foundation 要求，在项目主页保留 **Code signing policy**，并写明团队角色。
3. 到 [https://signpath.org/apply.html](https://signpath.org/apply.html) 提交申请。审核可能需要补充项目知名度或使用情况说明。
4. 获批并完成后台配置后，先用测试策略跑通一次签名，确认 Artifact Configuration、Trusted Build 和 GitHub App 都正常。
5. 正式发布时，SignPath 会创建签名请求。审批人打开工作流日志里的 `Signing request URL`，在 SignPath 网页上批准。
6. 工作流最多等待 5 小时。超时后可以在批准完成后重新运行该次工作流；不要为了省事改成跳过审批。

审批人、提交人和仓库维护者都应开启 GitHub 与 SignPath 的多因素认证。

## 6. Git Tag 发布

发布前把下面三个文件的版本改成同一个新版本：

- `package.json`
- `src-tauri/tauri.conf.json`
- `src-tauri/Cargo.toml`

然后提交并推送 Tag，例如：

```powershell
git tag v0.1.1
git push origin v0.1.1
```

也可以继续使用不带 `v` 的三段版本 Tag，例如 `0.1.1`。Tag 必须和 `tauri.conf.json` 的版本一致。

推送 Tag 后，GitHub Actions 会：

1. 构建 Windows NSIS 安装包
2. 上传未签名 Artifact
3. 提交 SignPath 签名请求并等待人工审批
4. 验证 Authenticode 签名
5. 把已签名 EXE 上传到对应 GitHub Release

如果该 Tag 已经有 Release，工作流只上传或覆盖安装包，不改原来的 Release 说明。如果还没有 Release，工作流会创建 Release，并用 GitHub 自动生成的说明作为首次发布内容。

当前 GitHub 上已有预发布 `0.1`，其中的安装包是未签名文件。新的正式流程不会再把未签名安装包当作正式下载文件发布。

## 7. 验证 Windows EXE 签名

下载 Release 中的安装包后，在 PowerShell 中执行：

```powershell
Get-AuthenticodeSignature ".\LocalShell Lite_0.1.1_x64-setup.exe" | Format-List Status, StatusMessage, SignerCertificate, TimeStamperCertificate
```

也可以使用仓库脚本：

```powershell
.\.github\scripts\verify-authenticode.ps1 -Path ".\LocalShell Lite_0.1.1_x64-setup.exe"
```

通过条件：

- `Status` 为 `Valid`
- 能读到签名者证书
- 能读到时间戳证书
- 签名者和时间戳证书链验证通过

未签名或验证失败的文件不能当作正式安装包分发。

SignPath Foundation 证书的发布者名称是 `SignPath Foundation`。新证书在下载量较少时，Windows SmartScreen 仍可能提示“Windows 已保护你的电脑”，这和签名是否有效是两件事。

## 8. 常见错误

| 现象 | 处理 |
| --- | --- |
| Tag 与 `tauri.conf.json` 版本不一致 | 先改三个版本文件，再打对应 Tag |
| `缺少 SignPath 配置` | 在 GitHub 填写 Secret 和 Variables，确认名称完全一致 |
| `正式发布必须使用正式签名策略` | 把 `SIGNPATH_SIGNING_POLICY_SLUG` 改成正式策略，不要使用测试策略 |
| SignPath 提示 artifact 结构不匹配 | 确认 Artifact Configuration 根节点是 `<zip-file>`，路径是 `LocalShell Lite_<version>_x64-setup.exe` |
| SignPath 提示 trusted build 失败 | 确认使用 GitHub 托管 Runner、已安装 SignPath GitHub App、项目已链接 `GitHub.com` |
| 签名请求一直等待 | 打开日志中的 SignPath URL 完成人工审批 |
| 等待超时 | 审批完成后重新运行该工作流 |
| `Authenticode 验证失败` | 不要发布该文件。检查 SignPath 是否真的完成签名，以及下载到的是否为签名后的 Artifact |
| Release 上传失败 | 确认发布 Job 有 `contents: write`，并且 Tag 已存在于 GitHub |
| NSIS 构建失败 | 先在本地执行 `npm ci` 和 `npx tauri build --bundles nsis`，对照 Actions 日志 |
| PowerShell 参数传递异常 | 本地使用 `npx tauri build --bundles nsis`；工作流在 `cmd` 中执行 `npm run tauri -- build --bundles nsis` |

本地未签名安装包可以用下面的命令确认当前状态：

```powershell
Get-AuthenticodeSignature ".\src-tauri\target\release\bundle\nsis\LocalShell Lite_0.1.0_x64-setup.exe"
```

在完成 SignPath 签名前，这个命令应返回 `NotSigned`。
