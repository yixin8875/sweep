# Sweep — 跨平台桌面清理工具（Tauri 2）

**Sweep** — *One sweep. Zero clutter.* 一个个人跨平台桌面清理工具：界面参考 [Mole PC](https://mole.fit/zh/windows)，所有扫描、清理、卸载、优化与磁盘分析操作都由开源的 [tw93/Mole](https://github.com/tw93/Mole) CLI 在本机执行。

应用使用 **Tauri 2（Rust 后端）+ React 18（前端）**，Windows 使用系统 WebView2，macOS 使用系统 WKWebView，不打包 Chromium。

本仓库是独立项目，与 Mole 官方无关联，不包含官方付费版本的任何代码或资源。请支持官方版本。

## 平台支持

| 功能 | Windows 10/11 | macOS 12+ (Intel / Apple Silicon) |
| --- | --- | --- |
| 清理 / 软件 / 优化 / 分析 / 状态 | ✅ | ✅ |
| 托盘状态面板 | ✅ | ✅ |
| 全屏清洁屏幕 | ✅ | ✅ |
| 打包格式 | NSIS 安装包 | `.app` / `.dmg` |

macOS 安装包必须在 macOS 上构建（Apple SDK 与 `codesign` 无法在 Windows 交叉生成），仓库已提供 GitHub Actions 工作流自动产出 arm64 / x64 两种 DMG。

## 界面

- **清理** — `mo clean --dry-run` 实时扫描，地球主题，结果按分类列出，确认后执行 `mo clean`
- **软件** — 已安装应用列表、应用大小排序、多选卸载、卸载残留清理（缓存 / 配置目录，可选注册表残留）、更新检查、启动项开关
- **优化** — `mo optimize` 一键优化，实时输出日志
- **分析** — 磁盘目录树图（treemap）、面包屑钻取、右键打开 / 定位 / 移到回收站
- **状态** — 健康度、CPU / GPU / 内存 / 电池 / 磁盘 / 网络卡片与高占用进程
- **托盘面板** — 从系统托盘打开的状态速览，含常亮与清洁屏幕
- **全屏清洁屏幕** — 纯黑全屏遮罩，点击或按 Esc / 空格退出
- **自动更新** — 启动时检查 GitHub Releases，签名校验后下载安装并重启；可在设置中关闭自动检查，或在“关于”里手动检查

## 开发

要求 Node.js 20+、Rust 1.77+：

- **Windows**：Visual Studio Build Tools（MSVC）与 WebView2 Runtime（Windows 11 已内置）
- **macOS**：Xcode Command Line Tools（`xcode-select --install`）

```powershell
npm install
npm run dev
```

`npm run dev` 会启动 Vite 与 `tauri dev`。仅调试前端时可运行 `npm run dev:renderer`，然后在浏览器打开 `http://localhost:1420`（此时 `window.sweep` 不存在，界面数据与操作不可用）。

### 构建与打包

```powershell
npm run build          # 类型检查 + 构建前端到 dist-renderer/
npm run dist           # 构建当前平台安装包
npm run dist:win       # Windows NSIS
npm run dist:mac       # 当前 Mac 架构的 .app + DMG（含更新器 .app.tar.gz）
npm run dist:mac:universal  # Intel + Apple Silicon 通用 .app + DMG
```

`tauri build` 会生成更新签名产物，因此本地打包前需要设置更新私钥（私钥由 `tauri signer generate` 生成，放在仓库之外）：

```powershell
$env:TAURI_SIGNING_PRIVATE_KEY = Get-Content "$HOME\.tauri\sweep.key" -Raw
npm run dist:win
```

GitHub Actions 使用仓库 Secrets 中的同名变量；完整发版步骤见 [`docs/release.md`](docs/release.md)。

产物位于：

```
src-tauri/target/release/bundle/nsis/     # Windows 安装包
src-tauri/target/release/bundle/macos/    # macOS .app 与 .app.tar.gz（更新器）
src-tauri/target/release/bundle/dmg/      # macOS DMG（未指定 --target 时）
src-tauri/target/<triple>/release/bundle/
```

### macOS 权限说明

Sweep 的清理与卸载需要读取用户目录、缓存和部分系统位置。首次运行后请在“系统设置 → 隐私与安全性 → 完全磁盘访问权限”中加入 `Sweep.app` 并重新启动，否则部分扫描结果会缺失。软件页的“检查更新”依赖本机已安装的 Homebrew（`brew outdated --json=v2`）；未安装时该功能返回空列表。

### macOS 打包与签名

在 macOS 上直接执行 `npm run dist:mac` 可得到未签名 DMG，适合本机测试。应用首次运行时会自动为内置 CLI 补上可执行权限；如果要在签名前固定权限（避免运行时修改已签名 bundle），可先执行：

```bash
chmod +x resources/mole-cli-macos/*/mole resources/mole-cli-macos/*/mo
find resources/mole-cli-macos -path '*/bin/*' -type f -exec chmod +x {} +
```

首次打开未签名应用需在“系统设置 → 隐私与安全性”中允许，或对已安装应用执行：

```bash
xattr -dr com.apple.quarantine /Applications/Sweep.app
```

对外分发建议签名并公证。Tauri CLI 会读取以下环境变量；仓库的 CI 工作流会在提供证书 secret 时自动导入证书：

| 变量 | 用途 |
| --- | --- |
| `APPLE_CERTIFICATE` | Developer ID Application 证书（base64 编码的 .p12） |
| `APPLE_CERTIFICATE_PASSWORD` | .p12 密码 |
| `APPLE_SIGNING_IDENTITY` | 如 `Developer ID Application: Name (TEAMID)` |
| `APPLE_ID` / `APPLE_PASSWORD` / `APPLE_TEAM_ID` | 公证所需的 Apple ID、App 专用密码与团队 ID |

CI 见 [`.github/workflows/build.yml`](.github/workflows/build.yml)：手动触发或推送 `v*` 标签时，会并行构建 Windows x64、macOS arm64 与 macOS x64 安装包并上传为 Actions artifacts；[`.github/workflows/ci.yml`](.github/workflows/ci.yml) 在每次推送与 PR 上运行前端测试、类型检查与 Rust 测试。

签名、公证、SmartScreen 与未签名安装路径的完整步骤见 [`docs/release.md`](docs/release.md)。内置 Mole CLI 的版本、GPLv3 来源与源码获取方式见 [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md)。

### Windows 打包提示

NSIS 安装包默认使用 `downloadBootstrapper`：目标机器缺少 WebView2 时会在安装阶段联网下载。若要离线安装，可把 `src-tauri/tauri.conf.json` 中的 `bundle.windows.webviewInstallMode` 改为 `embedBootstrapper` 或 `offlineInstaller`，代价是安装包体积增加。

## 目录结构

```
src-tauri/            Tauri 2 Rust 后端
  src/cli.rs          Mole CLI 发现、调用、输出解析、应用列表与图标提取
  src/commands.rs     全部 invoke 命令（清理 / 软件 / 优化 / 分析 / 状态 / 托盘）
  src/tray.rs         系统托盘、托盘面板窗口、全屏清洁屏幕
  src/state.rs        运行状态、取消令牌、统计持久化、常亮
  capabilities/       Tauri 窗口权限（main / tray / cleanscreen）
  tauri.conf.json     窗口、CSP、打包与资源映射
src/renderer/         React 界面（五个标签页、托盘面板、清洁屏幕）
  src/lib/sweepApi.ts 用 Tauri invoke/listen 实现渲染层的 window.sweep API
src/shared/           前后端共享的类型
resources/            内置 Mole CLI（GPLv3）与 Sweep 托盘图标（行星贴图由前端 public/ 打包）
brand/                Sweep 品牌资料：设计说明、图标概念与 1024 母版
  mole-cli/           Windows CLI（PowerShell 封装 + status.exe / analyze.exe）
  mole-cli-macos/     macOS CLI，按 arm64 / x64 分目录，含 status-go / analyze-go
```

托盘面板与清洁屏幕复用同一份前端产物，通过 `index.html?route=tray` 与 `index.html?route=cleanscreen` 区分入口。

## 数据与隐私

应用不发送任何遥测数据。唯一的外部请求是检查更新时访问 GitHub Releases 的 `latest.json` 与安装包（可在设置中关闭自动检查）；更新包必须通过内置公钥签名校验才会安装。所有清理命令在本机通过子进程调用内置 CLI 执行：

- Windows：`powershell.exe -NoProfile -ExecutionPolicy Bypass` 调用 `mole.ps1`
- macOS：`/bin/bash` 调用 `mole`，首次运行时为脚本与 Go 二进制补上可执行权限

累计统计保存在 Tauri 应用数据目录下的 `state.json`：

- Windows：`%APPDATA%\com.sweep.desktop\state.json`
- macOS：`~/Library/Application Support/com.sweep.desktop/state.json`

从旧的 Mole 版本升级时，首次读取会回退到 `local.mole.pc.clone/state.json`，之后的统计写入新目录。Windows 启动项备份同样迁移到 `%APPDATA%\sweep-desktop\`。

```json
{ "stats": { "cleanedBytes": 0, "uninstalled": 0, "optimized": 0 } }
```

分析页的“移到回收站”使用 `trash` crate，不会直接删除文件，并会拒绝系统盘根目录、用户主目录、`C:\Windows`、`/Applications`、`/System` 等受保护路径。

Windows 的注册表残留清理是可选的高级功能（设置或残留弹窗中开启，默认关闭）。它只匹配软件名或发布商相关的 `Software` 子键，以及 `Uninstall` 下 `DisplayName` 完全一致的条目，并拒绝共享/系统根键；每个键在 `reg delete` 前都会先导出到应用数据目录的 `registry-backups/<时间戳>/`，备份失败则跳过。`HKLM` 项需要以管理员身份运行应用才能勾选。

## 第三方许可与署名

- **Mole CLI** — [tw93/Mole](https://github.com/tw93/Mole)，GPLv3。内置版本：Windows `resources/mole-cli/VERSION`（1.47.0），macOS `resources/mole-cli-macos/*/VERSION`（1.76.0）；许可证见各目录下的 `LICENSE`。本项目通过独立进程调用 CLI，未修改其源码。
- **行星贴图** — 太阳系行星表面贴图来自 [Solar System Scope](https://www.solarsystemscope.com/textures/)，CC BY 4.0。贴图经脚本投影为 640×640 球体 WebP，位于 `src/renderer/public/planets/`。
- **应用图标** — Sweep 原创标识，母版见 `brand/sweep-app-icon.svg`，依据 `npx tauri icon` 生成各平台图标。

## 免责声明

清理、卸载与进程结束等操作会修改系统状态。首次使用前请确认 CLI 的 dry-run 结果；因使用本软件造成的任何数据丢失或系统问题，作者不承担责任。
